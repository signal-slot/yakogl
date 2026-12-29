<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at f521b3ae with the lane-z lowerings off, shards 0..41

Plan #629, item splitsoff-tree-a (ROADMAP stage 5, issues #7 and #1281). It
continues `2026-12-29-mp2-gles2-f521b3ae-splitsoff`: the same image, the same
138-shard plan, the shards of 0..41 that slice did not run (all but 10, 27
and 34). The image runs every case under lane-z knob mode 2
(`src/core/gpu/vivante/knobs_lane_z.rs`: float literals in the constant file,
none of `fs_mul_zw_split`, `vs_mul_zw_split`, `dp_mul_mad`,
`vs_out_zw_split`), with the ring-init flop reset on. It is not the default
build: `variant=splitsoff`. Measured on the STM32MP257F-DK.

Every case has the status it has in the newest default slices
(`2026-12-26-mp2-gles2-c8a66147-shards000-022` and `-shards023-045`). There is
no Fail, Crash or NoResult, so no shard ran a second time. The cases that are
not Pass are NotSupported (shards 0, 29 and 30) and QualityWarning
(`rasterization.interpolation`, shard 31), the same cases as in the default
build.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `f521b3ae` (`f521b3ae963c37312a16561a3e1b209ea62800c8`), the image's tree (`sample: build tree=f521b3ae9` in each console) and the runner's checkout |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-29 |
| Image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- -DZEPHYR_MODULES=... -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON -DDEQP_SRC=<stage 1>/cts -DDEQP_BUILD=<stage 1>/build -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf -DCONFIG_DEQP_MP2_LANE_Z=y -DCONFIG_DEQP_MP2_LANE_Z_MODE=2`. Zephyr `af17c0c8`, SDK 1.0.1. `zephyr.bin`: 11,315,856 bytes, sha256 `e0017c9a27e5477554bb351a3bacdca3824053929d34592e487dfc23aaee4bb2`: built again here, byte for byte the image of the f521b3ae-splitsoff slice |
| `.config` | `CONFIG_DEQP_TEST_KNOBS=y`, `CONFIG_DEQP_MP2_LANE_Z_MODE=2`, `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` from its Kconfig default, `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y`, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y` (its default), no `CONFIG_DEQP_MP2_COLOROUT_T1`, no `CONFIG_YAKOGL_STM32MP2_GC_SH_EU_CG_OFF`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y` |
| Lifetime / bound | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `RUN_BOUND=700` |
| Shard plan | `manifest.tsv` has this slice's rows. `cases.txt` sha256 `47d14a5e…`, `shards/manifest.tsv` sha256 `a2926a32…`: the plan of the f521b3ae-splitsoff slice and of the c8a66147 default slices, so shard N holds the same cases |

## How the shards were run

Blind (`MP2_NO_CONSOLE=1`), the console text through the SD console channel
(`MP2_SDLOG=1`), with the unchanged sweep, one fresh boot per shard, for the
ranges 0-9, 11-26, 28-33 and 35-41:

    MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=700 BOARD_HOST=<from the lease> \
    MP2_RAMLOG_CONFIG=<image>/zephyr/.config \
    tools/cts/mp2-deqp-sweep.sh --first <n> --last <m> --budget-ms 12500 <image>/zephyr/zephyr.bin <sweep>

Each of the four calls exited 0: every shard was `row_eligible=yes`, none was
refused, not run or retried.

Each log is the sweep's own; only host paths were replaced (`<run>/`, `<tmp>/`).

An earlier attempt at this item, with the same image, was cut off by the farm
at shard 38, and its records were lost with the machine it ran on. None of it
is here: all 39 shards were run again. Its staged shard-38 image, still on the
card, was cleared with the runner's `disarm` before this run.

## What the consoles show (the same on all 39 boots)

```
gc_power: flop-reset on
I: flop reset: PPU job ran (input 0xfa854000 output 0xfa854180 shader 0xfa854300; opt-in)
deqp: lane-z level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none
deqp: lane-z mode=2 was=0 level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none
deqp: colorout-t1 off
deqp: lane-z mode 2
```

The level draw is compiled without the lowerings, so `level=exact` reads the
boot: no boot had the lane-z gain.

## Results by shard

| shard | boot1 |
|---|---|
| 0000 | 117 Pass, 8 NotSupported |
| 0001 | 125 Pass |
| 0002 | 125 Pass |
| 0003 | 125 Pass |
| 0004 | 125 Pass |
| 0005 | 125 Pass |
| 0006 | 125 Pass |
| 0007 | 125 Pass |
| 0008 | 125 Pass |
| 0009 | 125 Pass |
| 0011 | 125 Pass |
| 0012 | 125 Pass |
| 0013 | 125 Pass |
| 0014 | 125 Pass |
| 0015 | 125 Pass |
| 0016 | 125 Pass |
| 0017 | 125 Pass |
| 0018 | 125 Pass |
| 0019 | 125 Pass |
| 0020 | 125 Pass |
| 0021 | 125 Pass |
| 0022 | 125 Pass |
| 0023 | 125 Pass |
| 0024 | 125 Pass |
| 0025 | 125 Pass |
| 0026 | 125 Pass |
| 0028 | 125 Pass |
| 0029 | 108 Pass, 17 NotSupported |
| 0030 | 116 Pass, 9 NotSupported |
| 0031 | 120 Pass, 5 QualityWarning |
| 0032 | 125 Pass |
| 0033 | 125 Pass |
| 0035 | 125 Pass |
| 0036 | 125 Pass |
| 0037 | 125 Pass |
| 0038 | 125 Pass |
| 0039 | 125 Pass |
| 0040 | 125 Pass |
| 0041 | 125 Pass |

## Limits

- Every boot is a warm one (Linux `reboot`). The fault's pattern is known to
  change with a power-on, and the board cannot be power-cycled from the farm.
- All four lowerings are off together; none was judged alone.
- Shards 42..137 are not here, and gl_test did not run.

## Verdicts

One line per run, as the runner printed it, in shard order.

```
board-stm32mp2.sh stm32mp257f-dk shard-0000 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0001 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0002 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0003 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0004 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0005 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0006 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0007 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0008 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0009 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0011 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0012 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0013 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=206s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0014 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0015 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0016 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0017 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0018 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0019 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0020 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0021 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0022 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0023 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0024 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=59s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0025 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=76s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0026 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=76s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0028 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0029 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0030 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0031 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0032 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0033 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0035 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0036 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0037 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0038 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0039 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0040 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=50s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0041 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```
