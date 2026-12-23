<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 27e77735: the mp2 gles2 families' shards under lane-z knob mode 7 (PPU flop reset), through the SD console channel

Plan #548, item dk-deqp-rerun (ROADMAP stage 5, issues #7 and #1281). The
same shards as the baseline arm of this session
(`../2026-12-23-mp2-gles2-27e77735-rerun-base/`): every shard with a Fail in
the DK's whole tree at 7d917455 (families `lanez-fs-arithmetic`,
`lanez-fs-dynamic-indexing`, `lanez-vs-arithmetic`: 34, 46..48, 58..62,
79..82) and the texture shards 118..120. The arm is the one
dk-ab56-session's gl_test slice showed to lower lane z
(`../2026-12-23-mp2-gltest-820b658f-lanezab/`, arm 7): lane-z knob mode 7,
`LANE_Z_FLOP_RESET` of `src/core/gpu/vivante/knobs_lane_z.rs`. The shaders
compile as under mode 0 (the ST profile's default splits included), and on
the ST part every frame's stream opens with galcore's PPU flop-reset job
before the context init. A test knob: `variant=lanez-mode7`, apart from the
default state. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `27e77735` (`27e77735f63fb2477e8903e2befd1d6883c737a9`), the image's tree (`sample: build tree=27e77735f` in each console) and the runner's checkout (`build 27e77735f` in each log's first runner line) |
| Stage 1 | the DK's own: VK-GL-CTS `93bca01`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-23 (the baseline arm's) |
| Image | the baseline arm's build line plus `-DCONFIG_DEQP_MP2_LANE_Z_MODE=7`: `zephyr.bin` 11,254,928 bytes, sha256 `276a5033ab3e523285f6462719f7d7cba6886cb714a3a9b72f2873c8fd6a2598`. `.config`: `CONFIG_DEQP_MP2_LANE_Z_MODE=7`, `CONFIG_DEQP_MP2_LANE_Z_KNOB=y`, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`, no `CONFIG_DEQP_MP2_COLOROUT_T1`, no `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET` (each console: `gc_power: flop-reset off`), no `CONFIG_YAKOGL_STM32MP2_GC_SH_EU_CG_OFF`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y` |
| Case slot | room 16,383 bytes; each shard's slot image is the `image sha256` of its runner line |
| Lifetime / bound | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `RUN_BOUND=700` |
| Shard plan | `manifest.tsv` has this slice's rows |

## How the shards were run (2026-12-23)

An ssh-only session: no serial console, no display, no reset line. Every run
blind (`MP2_NO_CONSOLE=1`), its console copied by the image from the printk
ring (`tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf`: 1 MiB at
0xc0000000) to raw card sectors before its PSCI reset and read back over ssh
by the runner (`MP2_SDLOG=1`, `tools/board-stm32mp2.sh` header). Per range,
in this order: baseline 34, flop-reset-init 34 and baseline 46..48,
flop-reset-init 46..48 (`../2026-12-23-mp2-gles2-27e77735-flopinit/`), then
mode 7 34 and 46..48, then baseline and mode 7 alternating for 58..62,
79..82 and 118..120, each range with:

    MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=700 BOARD_HOST=<from the lease> \
    MP2_RAMLOG_CONFIG=<image>/zephyr/.config \
    tools/cts/mp2-deqp-sweep.sh --first <n> --last <m> --budget-ms 12500 <image>/zephyr/zephyr.bin <sweep>

for 34, 46..48, 58..62, 79..82 and 118..120. (`MP2_RAMLOG_CONFIG` is
needed: the runner looks for `.config` beside the slot copy it is given,
`<sweep>/slot-NNNN.bin`, and refuses without it.) The case list and the
plan are the 7d917455 sweep's: `cases.txt` sha256 `47d14a5e…`, 17,165
cases (`mp2-deqp-sweep.sh --dry-run` printed 17165), `shards/manifest.tsv`
sha256 `a2926a32…`, so shard N holds the same cases here and in
`tools/cts/log/2026-12-23-mp2-gles2-7d917455-*`. Every shard's sources line:
`console_source=sdlog sdlog=ok row_eligible=yes sdlog_lost=-`, counted; no
shard was retried. Each `shard-NNNN.log` is the sweep's: the runner's output,
then that run's `console.txt` (the decoded ring, from the image's first line
to `mp2: sdlog wrote 2048 sectors at 10485760`). Before the commit, host
paths (`<workspace>`, `<run>`) were replaced and control bytes written as
`\xNN`; the runner had already replaced the board's host name
(`<board-host>`) and IPv4 addresses. `mp2-log-redact-check.sh` on this
directory: clean. `cases.tsv` and `slice.txt` were written by
`tools/cts/mp2-deqp-results.py --slice` from the raw shard logs; `slices.py
cases` over the redacted logs gives the same `cases.tsv`.

Before the first shard and after the last, `tools/board-stm32mp2.sh status`
read `install: ok`, `left behind: nothing recorded`, `stock boot files:
unchanged since install`; `/boot/yakogl` held only its backup afterwards.
(The card was `mmcblk1` before and `mmcblk2` after; the runner resolves it.)
## Boot level, level under the mode, and Fail per shard

`boot level` is the `deqp: lane-z level=` line, read under mode 0 before
the mode is set; `under mode 7` is the `deqp: lane-z mode=7 was=0 level=...`
line, the same frame drawn again once the knob is on (its column-pair counts
exact/low/high/other).

| shard | boot level | under mode 7 | Fail |
|---|---|---|---|
| 0034 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0046 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0047 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0048 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0058 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0059 | low | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0060 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0061 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0062 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0079 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0080 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0081 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0082 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0118 | low | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0119 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |
| 0120 | high | exact (even 2048/0/0/0, odd 2048/0/0/0) | 0 |

Every shard passes all its cases (Pass, and the 14 QualityWarning cases of
`texture.mipmap.*.generate` that the baseline arm and the X2 give too), on
high and low boots alike, and the frame drawn under the mode reads `exact`
on every boot: the flop reset at the frame's open takes the gain away.

## Verdicts

One line per shard, as the runner printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0046 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0058 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0060 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0061 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0062 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0081 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0082 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0118 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0119 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0120 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=77s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```
