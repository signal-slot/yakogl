<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at f521b3ae with the lane-z lowerings off and the ring-init flop reset on

Plan #629, item lanez-off-deqp (ROADMAP stage 5, issues #7 and #1281). The
question: do the cases that failed for the DK's per-boot lane-z fault still
pass without the four compiler lowerings of the ST row (`fs_mul_zw_split`,
`vs_mul_zw_split`, `dp_mul_mad`, `vs_out_zw_split`,
`src/core/gpu/vivante/profile.rs`) when the ring-init flop reset is on? The
image runs every case under lane-z knob mode 2
(`src/core/gpu/vivante/knobs_lane_z.rs`: float literals in the constant file,
none of the four lowerings). It is not the default build: `variant=splitsoff`.
Measured on the STM32MP257F-DK.

Every case on every boot has the status it has in the newest default slices
(`2026-12-26-mp2-gles2-c8a66147-*`); there is no Fail. The only non-Pass
results are the 14 QualityWarning cases of `texture.mipmap.cube.generate` in
shard 119, which the default build gives too.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `f521b3ae` (`f521b3ae963c37312a16561a3e1b209ea62800c8`), the image's tree (`sample: build tree=f521b3ae9` in each console) and the runner's checkout |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-29 |
| Image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- -DZEPHYR_MODULES=... -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON -DDEQP_SRC=<stage 1>/cts -DDEQP_BUILD=<stage 1>/build -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf -DCONFIG_DEQP_MP2_LANE_Z=y -DCONFIG_DEQP_MP2_LANE_Z_MODE=2`. Zephyr `af17c0c8`, SDK 1.0.1. `zephyr.bin`: 11,315,856 bytes, sha256 `e0017c9a27e5477554bb351a3bacdca3824053929d34592e487dfc23aaee4bb2` |
| `.config` | `CONFIG_DEQP_TEST_KNOBS=y` (always on, no prompt), `CONFIG_DEQP_MP2_LANE_Z_MODE=2`, `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` from its Kconfig default, `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y`, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y` (its default), no `CONFIG_DEQP_MP2_COLOROUT_T1`, no `CONFIG_YAKOGL_STM32MP2_GC_SH_EU_CG_OFF`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y` |
| Lifetime / bound | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `RUN_BOUND=700` |
| Shard plan | `manifest.tsv` has this slice's rows. `cases.txt` sha256 `47d14a5e…`, `shards/manifest.tsv` sha256 `a2926a32…`: the plan of `../2026-12-24-mp2-gles2-b4282dbb-flopdefault/`, so shard N holds the same cases |

## Which shards

- Named: the 11 shards of the b4282dbb-flopdefault slice, on two boots each
  (`boot1/`, `boot2/`).
- Extra, on one boot each (`boot1/`): shards that failed most before any
  lowering. The 2f540d98 slices stop at shard 114, so the colour-texture
  shards 116-119 were taken from the 7abb37b1 slices, also before any
  lowering. Then `fbo.render` (10), `fragment_ops.interaction` (27) and the
  shader arithmetic, swizzle and indexing shards.

Fail counts of the two sweeps before any lowering, and this slice:

| shard | set | Fail at 7abb37b1 | Fail at 2f540d98 | boot1 here | boot2 here |
|---|---|---|---|---|---|
| 0034 | named | 24 | 14 | 125 Pass | 125 Pass |
| 0046 | named | 5 | 5 | 125 Pass | 125 Pass |
| 0047 | named | 34 | 32 | 125 Pass | 125 Pass |
| 0048 | named | 0 | 1 | 125 Pass | 125 Pass |
| 0058 | named | 5 | 5 | 125 Pass | 125 Pass |
| 0059 | named | 19 | 18 | 125 Pass | 125 Pass |
| 0060 | named | 14 | 1 | 125 Pass | 125 Pass |
| 0062 | named | 11 | 7 | 125 Pass | 125 Pass |
| 0079 | named | 2 | 3 | 125 Pass | 125 Pass |
| 0080 | named | 13 | 13 | 125 Pass | 125 Pass |
| 0082 | named | 19 | 2 | 125 Pass | 125 Pass |
| 0010 | extra | 12 | 12 | 125 Pass | not run |
| 0027 | extra | 8 | 11 | 125 Pass | not run |
| 0044 | extra | 17 | 17 | 125 Pass | not run |
| 0067 | extra | 45 | 41 | 125 Pass | not run |
| 0077 | extra | 42 | 45 | 125 Pass | not run |
| 0085 | extra | 24 | 24 | 125 Pass | not run |
| 0092 | extra | 38 | 38 | 125 Pass | not run |
| 0093 | extra | 29 | 38 | 125 Pass | not run |
| 0099 | extra | 25 | 25 | 125 Pass | not run |
| 0100 | extra | 42 | 36 | 125 Pass | not run |
| 0104 | extra | 27 | 46 | 125 Pass | not run |
| 0110 | extra | 45 | 45 | 125 Pass | not run |
| 0116 | extra | 71 | not run | 125 Pass | not run |
| 0117 | extra | 125 | not run | 125 Pass | not run |
| 0118 | extra | 121 | not run | 125 Pass | not run |
| 0119 | extra | 109 | not run | 111 Pass, 14 QualityWarning | not run |

## How the shards were run

Blind (`MP2_NO_CONSOLE=1`), the console text through the SD console channel
(`MP2_SDLOG=1`), one call of the unchanged sweep per shard, one fresh boot per
shard:

    MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=700 BOARD_HOST=<from the lease> \
    MP2_RAMLOG_CONFIG=<image>/zephyr/.config \
    tools/cts/mp2-deqp-sweep.sh --first <n> --last <n> --budget-ms 12500 <image>/zephyr/zephyr.bin <sweep>

Every sweep call exited 0 and no shard was retried. Each log is the sweep's
own; only the sweep directory's path was replaced, by `<run>/`. The runner's
hook was absent before the session, was installed for it and was uninstalled
after it.

## What the consoles show (the same on all 38 boots)

```
gc_power: flop-reset on
I: flop reset: PPU job ran (input 0xfa854000 output 0xfa854180 shader 0xfa854300; opt-in)
deqp: lane-z level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none
deqp: lane-z mode=2 was=0 level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none
deqp: colorout-t1 off
deqp: lane-z mode 2
deqp: summary: 125 cases begun, 125 with a result, 0 without
```

The level draw is compiled without the lowerings, so `level=exact` reads the
boot: no boot had the lane-z gain. No console has an `E:` line or a
`not idle` line.

## Limits

- Every boot is a warm one (Linux `reboot`). The fault's pattern is known to
  change with a power-on, and the board cannot be power-cycled from the farm.
- All four lowerings are off together; none was judged alone.
- 3375 of the 17,165 cases ran. Not among them: shard 86 and the
  `loops.*_dynamic_iterations` vertex cases, which failed in sweeps before
  the vertex split.
- gl_test did not run. `vs_out_zw_split` rests on gl_test case 182 as well as
  on dEQP cases (`docs/notes/stm32mp257f-dk-lane-z.md` 6.12).

## Verdicts

One line per run, as the runner printed it: boot1, then boot2, each in shard
order.

```
board-stm32mp2.sh stm32mp257f-dk shard-0010 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0027 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=73s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0044 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0046 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0058 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0060 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0062 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0067 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0077 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0082 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0085 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0092 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0093 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0099 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=50s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0100 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0104 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0110 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0116 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0117 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0118 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0119 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=59s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0046 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0058 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0060 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0062 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0082 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```
