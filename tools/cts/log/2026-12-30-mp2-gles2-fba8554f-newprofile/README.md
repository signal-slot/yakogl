<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at the new default lane-z profile, fba8554f, 15 shards

Plan #629, item profile-check-run (ROADMAP stage 5, issues #7 and #1281).
Commit `1a28d2f91` turned two of the ST row's four lane-z lowerings off
(`dp_mul_mad`, `vs_out_zw_split`) and kept two (`fs_mul_zw_split`,
`vs_mul_zw_split`; `src/core/gpu/vivante/profile.rs`). The earlier slices had
all four on or all four off. Question: do the cases the lowerings once fixed
pass on the combination that landed? This is the default build: no lane-z
knob is set. Measured on the STM32MP257F-DK.

Every one of the 1,875 cases is a Pass. No case has another status than in the
splitsoff slices (`2026-12-29-mp2-gles2-f521b3ae-splitsoff*`, no lowering) or
in the earlier default slices (`2026-12-26-mp2-gles2-c8a66147-shards*`, all
four lowerings).

## What ran, against what

| | |
|---|---|
| Commit | origin/main `fba8554f` (`fba8554f8e1d693db05aa60e3704fa4a55e20b39`), the image's tree (`sample: build tree=fba8554f8` in each console) and the runner's checkout |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-30 |
| Image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- -DZEPHYR_MODULES=... -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON -DDEQP_SRC=<stage 1>/cts -DDEQP_BUILD=<stage 1>/build -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf`. Zephyr `af17c0c8`, SDK 1.0.1. `zephyr.bin`: 11,318,384 bytes, sha256 `c0aaf8eef076a58297b485aae20718a8d658f8130e02bb4a40cc10db02af43d1` |
| `.config` | `CONFIG_DEQP_MP2_LANE_Z_MODE=0`, no `CONFIG_DEQP_MP2_LANE_Z`, `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` from its Kconfig default, `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y`, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y` (its default), no `CONFIG_DEQP_MP2_COLOROUT_T1`, no `CONFIG_YAKOGL_STM32MP2_GC_SH_EU_CG_OFF`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y` |
| Lifetime / bound | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `RUN_BOUND=700` |
| Shard plan | `manifest.tsv` has this slice's rows. `cases.txt` sha256 `47d14a5e…`, `shards/manifest.tsv` sha256 `a2926a32…`: the plan of the splitsoff and the `c8a66147` slices, so shard N holds the same cases |

## Which shards

"mode slices": the distinct cases with a Fail in any arm of
`2026-12-24-mp2-gles2-e52a3708-mode4`, `-mode4-default`, `-mode4-default3`,
`2026-12-24-mp2-gles2-d19a6da4-mode13` and
`2026-12-25-mp2-gles2-769b7a3c-mode12`, `-mode12-default` (the mode-12 pair
has none). They are 61, all in the first nine shards below. "sweeps": the
distinct cases with a Fail in the sweeps with a part of the lowerings on
(`2026-12-22-mp2-gles2-f2538b20-shards*`, `2026-12-23-mp2-gles2-f1a37b23-*`,
`2026-12-23-mp2-gles2-7d917455-shards*`). They filled the six places left,
most cases first. Of the 115 cases in either set, 108 are in these 15
shards; the other seven are in shards 46, 55, 58 and 98.

| shard | mode slices | sweeps | here, one boot |
|---|---|---|---|
| 0047 | 13 | 10 | 125 Pass |
| 0059 | 8 | 8 | 125 Pass |
| 0079 | 2 | 2 | 125 Pass |
| 0080 | 8 | 9 | 125 Pass |
| 0082 | 6 | 6 | 125 Pass |
| 0077 | 12 | 12 | 125 Pass |
| 0076 | 8 | 8 | 125 Pass |
| 0048 | 2 | 2 | 125 Pass |
| 0062 | 2 | 2 | 125 Pass |
| 0085 | 0 | 18 | 125 Pass |
| 0084 | 0 | 9 | 125 Pass |
| 0034 | 0 | 6 | 125 Pass |
| 0083 | 0 | 6 | 125 Pass |
| 0078 | 0 | 4 | 125 Pass |
| 0060 | 0 | 3 | 125 Pass |

## Against the earlier slices

Each case of `cases.tsv` was compared by name with the four slices
`2026-12-29-mp2-gles2-f521b3ae-splitsoff*` and with the six slices
`2026-12-26-mp2-gles2-c8a66147-shards*`. Both sets hold all 1,875 cases, and
no status differs in either comparison. So no shard was run on a second boot.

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

## What the consoles show

```
     15 deqp: lane-z level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none
     15 deqp: lane-z mode=0
     15 deqp: summary: 125 cases begun, 125 with a result, 0 without
     15 gc_power: flop-reset on
```

(the count is the number of boots). The level draw is compiled without the
lowerings, so `level=exact` reads the boot: a boot with that line had no
lane-z gain.

## Limits

- Every boot is a warm one (Linux `reboot`). The fault's pattern is known to
  change with a power-on, and the board cannot be power-cycled from the farm.
- 15 of the 138 shards ran.

## Verdicts

One line per run, as the runner printed it, in shard order.

```
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0060 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0062 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0076 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0077 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0078 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0082 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0083 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0084 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0085 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```
