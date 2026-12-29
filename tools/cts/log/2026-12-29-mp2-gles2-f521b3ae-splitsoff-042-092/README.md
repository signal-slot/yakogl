<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at f521b3ae with the lane-z lowerings off, shards 42-92 not in the first splitsoff slice

Plan #629, item splitsoff-tree-b (ROADMAP stage 5, issues #7 and #1281). It
continues `2026-12-29-mp2-gles2-f521b3ae-splitsoff` (item lanez-off-deqp)
with the same image, plan and commands: do the DK's dEQP-GLES2 cases still
pass without the four compiler lowerings of the ST row (`fs_mul_zw_split`,
`vs_mul_zw_split`, `dp_mul_mad`, `vs_out_zw_split`,
`src/core/gpu/vivante/profile.rs`) when the ring-init flop reset is on? Every
case runs under lane-z knob mode 2
(`src/core/gpu/vivante/knobs_lane_z.rs`). It is not the default build:
`variant=splitsoff`. Measured on the STM32MP257F-DK.

Every case on every boot is a Pass, as it is in the newest default slices
(`2026-12-26-mp2-gles2-c8a66147-*`): no status differs, and there is no Fail,
Crash or NoResult.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `f521b3ae` (`f521b3ae963c37312a16561a3e1b209ea62800c8`), the image's tree (`sample: build tree=f521b3ae9` in each console) and the runner's checkout |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-29 |
| Image | `west build -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- -DZEPHYR_MODULES=... -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON -DDEQP_SRC=<stage 1>/cts -DDEQP_BUILD=<stage 1>/build -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf -DCONFIG_DEQP_MP2_LANE_Z=y -DCONFIG_DEQP_MP2_LANE_Z_MODE=2`. Zephyr `af17c0c8`, SDK 1.0.1. `zephyr.bin`: 11,315,856 bytes, sha256 `e0017c9a27e5477554bb351a3bacdca3824053929d34592e487dfc23aaee4bb2`: byte for byte the first splitsoff slice's image |
| `.config` | `CONFIG_DEQP_TEST_KNOBS=y`, `CONFIG_DEQP_MP2_LANE_Z_MODE=2`, `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` from its Kconfig default, `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y`, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`, no `CONFIG_DEQP_MP2_COLOROUT_T1`, no `CONFIG_YAKOGL_STM32MP2_GC_SH_EU_CG_OFF`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y` |
| Lifetime / bound | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `RUN_BOUND=700` |
| Shard plan | `manifest.tsv` has this slice's rows. `cases.txt` sha256 `47d14a5e…`, `shards/manifest.tsv` sha256 `a2926a32…`: the plan of the first splitsoff slice and of the `c8a66147` slices, so shard N holds the same cases |

## Which shards

Shards 42-92 without 44, 46-48, 58-60, 62, 67, 77, 79, 80, 82, 85 and 92,
which the first splitsoff slice has. Shard 86 and shards 52-56, which hold the
`loops.*_dynamic_iterations` vertex cases, ran first, on two boots each
(`boot1/`, `boot2/`); the others on one boot (`boot1/`).

Fail counts of the two sweeps before any lowering (from their `cases.tsv`),
and this slice:

| shard | Fail at 7abb37b1 | Fail at 2f540d98 | boot1 here | boot2 here |
|---|---|---|---|---|
| 0042 | 4 | 4 | 125 Pass | not run |
| 0043 | 12 | 12 | 125 Pass | not run |
| 0045 | 13 | 0 | 125 Pass | not run |
| 0049 | 0 | 0 | 125 Pass | not run |
| 0050 | 0 | 0 | 125 Pass | not run |
| 0051 | 0 | 0 | 125 Pass | not run |
| 0052 | 6 | 0 | 125 Pass | 125 Pass |
| 0053 | 6 | 0 | 125 Pass | 125 Pass |
| 0054 | 0 | 0 | 125 Pass | 125 Pass |
| 0055 | 6 | 0 | 125 Pass | 125 Pass |
| 0056 | 0 | 0 | 125 Pass | 125 Pass |
| 0057 | 0 | 0 | 125 Pass | not run |
| 0061 | 0 | 0 | 125 Pass | not run |
| 0063 | 11 | 0 | 125 Pass | not run |
| 0064 | 0 | 0 | 125 Pass | not run |
| 0065 | 18 | 8 | 125 Pass | not run |
| 0066 | 46 | 0 | 125 Pass | not run |
| 0068 | 24 | 20 | 125 Pass | not run |
| 0069 | 2 | 1 | 125 Pass | not run |
| 0070 | 12 | 12 | 125 Pass | not run |
| 0071 | 0 | 14 | 125 Pass | not run |
| 0072 | 0 | 0 | 125 Pass | not run |
| 0073 | 5 | 5 | 125 Pass | not run |
| 0074 | 1 | 0 | 125 Pass | not run |
| 0075 | 16 | 16 | 125 Pass | not run |
| 0076 | 14 | 7 | 125 Pass | not run |
| 0078 | 18 | 19 | 125 Pass | not run |
| 0081 | 7 | 0 | 125 Pass | not run |
| 0083 | 15 | 23 | 125 Pass | not run |
| 0084 | 18 | 18 | 125 Pass | not run |
| 0086 | 6 | 3 | 125 Pass | 125 Pass |
| 0087 | 0 | 0 | 125 Pass | not run |
| 0088 | 0 | 0 | 125 Pass | not run |
| 0089 | 0 | 0 | 125 Pass | not run |
| 0090 | 25 | 23 | 125 Pass | not run |
| 0091 | 16 | 18 | 125 Pass | not run |

## How the shards were run

Blind (`MP2_NO_CONSOLE=1`), the console text through the SD console channel
(`MP2_SDLOG=1`), one call of the unchanged sweep per shard, one fresh boot per
shard:

    MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=700 BOARD_HOST=<from the lease> \
    MP2_RAMLOG_CONFIG=<image>/zephyr/.config \
    tools/cts/mp2-deqp-sweep.sh --first <n> --last <n> --budget-ms 12500 <image>/zephyr/zephyr.bin <sweep>

Every sweep call exited 0 and no shard was retried. Each log is the sweep's own; only the sweep directory's path was
replaced, by `<run>/`. The runner's hook was absent before the session, was
installed for it and was uninstalled after it.

## What the consoles show (the same on all 42 boots)

```
gc_power: flop-reset on
deqp: lane-z mode=2 was=0 level=exact ...
deqp: lane-z mode 2
deqp: summary: 125 cases begun, 125 with a result, 0 without
```

The level draw is compiled without the lowerings, so `level=exact` reads the
boot: no boot had the lane-z gain.

## Limits

- Every boot is a warm one (Linux `reboot`). The fault's pattern is known to
  change with a power-on, and the board cannot be power-cycled from the farm.
- All four lowerings are off together; none was judged alone.

## Verdicts

One line per run, as the runner printed it: boot1, then boot2, each in shard
order.

```
board-stm32mp2.sh stm32mp257f-dk shard-0042 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0043 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0045 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0049 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0050 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0051 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0052 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0053 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0054 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0055 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0056 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0057 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0061 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0063 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0064 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0065 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0066 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0068 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0069 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0070 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0071 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0072 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0073 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0074 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0075 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=50s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0076 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0078 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0081 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0083 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0084 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0086 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0087 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0088 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0089 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0090 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=72s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0091 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0052 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0053 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0054 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0055 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0056 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0086 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```
