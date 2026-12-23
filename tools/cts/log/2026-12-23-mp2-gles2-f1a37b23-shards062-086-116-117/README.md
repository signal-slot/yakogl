<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at f1a37b23: the shaders.operator and texture.filtering.2d shards, with the boot level per shard

Plan #375, item dk-targeted-session (ROADMAP stage 5, issues #7 and #1281),
acceptance check c4: the fragment-arithmetic and `texture.filtering.2d`
shards of the DK's dEQP-GLES2 plan, from an image built only from the
origin/main tip `f1a37b23`. That commit holds the constant-file literals
(`4bba247ee`), the line-width fix (`67910ff41`) and the ST profile's fragment
mul/mad z/w split default (`87ac0838c`). The cases compile as the default
build does; the image adds one test knob, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`
(level-unsplit-deqp), which compiles only the level draw before the first
case with the split off, so every shard prints its boot's lane-z level
(`slice.txt`: `variant=level-unsplit`). Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `f1a37b23` (`f1a37b2313217f8d7357c5f79b991d9be9b0f197`), the image's tree (`sample: build tree=f1a37b231` in each console) and the runner's checkout, a detached worktree (`build f1a37b231` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-23 |
| Image | the stage 2 of `tools/cts/board-stage.sh stm32mp257f-dk deqp` at `f1a37b23` (`-DYAKOGL_WERROR=ON`, `-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"`, the `imx8mp-full-tree.txt` case table) plus `-DCONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`: `zephyr.bin` 11,237,928 bytes, sha256 `6d26199c320ca6d09f2d6aea53c67959f8b8b441073e2bbc7da999923e656b8b`, footprint 168,828,928 bytes (the runner's line). Its `.config`: `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y`, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`, `CONFIG_DEQP_MP2_LANE_Z_MODE=0` (`CONFIG_DEQP_MP2_LANE_Z` not set), no `CONFIG_DEQP_QUIET_STAMPS` |
| Case slot | `mp2-deqp-slot.py show`: room 16,383 bytes; each shard's slot image is the `image sha256` of its runner line |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600` |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at f1a37b23, expanded as `mp2-deqp-sweep.sh` does: 17,165 cases, the same list as the f2538b20 sweep |
| Shard plan | `mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500 --max-bytes 16383`: 138 shards, the same plan as the f2538b20 slices, so shard N holds the same cases there and here. Shards 62..86 hold every `dEQP-GLES2.functional.shaders.operator` case of the plan (62 and 86 begin and end with other groups); 116 and 117 hold every `functional.texture.filtering.2d` case (71 and 65 of them; 116 begins with `state_query.texture`, 117 ends with `texture.filtering.cube`). `manifest.tsv` has these rows |
| Baseline of the diff | the i.MX8MP's, `mp2-p9-diff.py`'s default |

## How the shards were run (2026-12-23)

`tools/cts/mp2-deqp-sweep.sh --first 62 --last 86 --budget-ms 12500
<zephyr.bin> <sweep>`, then the same with `--first 116 --last 117` into the
same directory (`BOARD_HOST` from the lease, `BOARD_CONSOLE_LOG=<file>`,
`RUN_BOUND=700`). Each shard was a row with the console file: after the
image's `mp2: board: run over: PSCI SYSTEM_RESET` line the leased console was
read from the end of the previous read up to the BL2 reset reason after it,
in one `serial_read` reply (`truncated` false), and appended through
`tools/console_unescape.py --json --since <offset>`; the replies join without
a gap. Each `shard-NNNN.log` is the sweep's own: the runner's output, then
that run's `console.txt` (the runner's `HH:MM:SS` stamps). Before the
commit, MAC addresses (`<mac>`), the e-mail address of the kernel's
`pps_core` line (`<email>`) and host paths (`<sweep>`, `<workspace>`,
`<run>`) were replaced and control bytes written as `\xNN`; the runner had
already replaced IPv4 addresses and the board's host name (`<board-host>`).
`mp2-log-redact-check.sh` on this directory: clean. The sweep's own exit was
1 both times, from that check on the raw logs before this redaction.

Before shard 62, `tools/board-stm32mp2.sh status` read `install: ok`, `left
behind: nothing recorded`. An earlier attempt of this item had been cut off
after shard 62's one-shot had run (its staged image already removed, the
one-shot variable already cleared by U-Boot); nothing of it is in this slice.

## Verdicts

One line per shard, as the runner printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0062 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0063 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0064 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0065 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0066 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0067 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0068 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0069 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0070 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0071 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0072 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0073 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0074 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0075 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0076 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=75s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0077 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0078 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0081 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0082 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0083 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0084 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0085 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0086 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0116 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0117 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000
```

`verdict=failed` is a shard with at least one `Fail` case; every boot was
`complete`, no shard reached the lifetime, no case was without a result.

The `mp2-p9-diff` last line over the 27 shard logs (`--cases` the 3,375
cases of these shards, `--exclude tools/cts/mp2-deqp-gles2-exclude.txt`):

```
mp2-p9-diff: shared 0, new 66, fixed 0, missing 0, excluded 0
```

## Boot level per shard

The image's `deqp: lane-z level=` line (64x64 scaled texel frame of
mp2_bootstate, drawn with the split off, `alpha=none` on every shard), with
the shard's Pass and Fail counts (`times.tsv` has the rest):

| shard | level | pass | fail |
| --- | --- | --- | --- |
| 62 | high | 125 | 0 |
| 63 | high | 125 | 0 |
| 64 | high | 125 | 0 |
| 65 | high | 125 | 0 |
| 66 | exact | 125 | 0 |
| 67 | low | 125 | 0 |
| 68 | high | 125 | 0 |
| 69 | high | 125 | 0 |
| 70 | low | 125 | 0 |
| 71 | high | 125 | 0 |
| 72 | high | 125 | 0 |
| 73 | low | 125 | 0 |
| 74 | high | 125 | 0 |
| 75 | high | 125 | 0 |
| 76 | high | 117 | 8 |
| 77 | high | 113 | 12 |
| 78 | high | 121 | 4 |
| 79 | high | 123 | 2 |
| 80 | low | 124 | 1 |
| 81 | low | 125 | 0 |
| 82 | high | 119 | 6 |
| 83 | high | 119 | 6 |
| 84 | high | 116 | 9 |
| 85 | high | 107 | 18 |
| 86 | high | 125 | 0 |
| 116 | high | 125 | 0 |
| 117 | high | 125 | 0 |

The failing cases are in `cases.tsv`. All but one are vertex-stage cases
(`*_vertex`); one is `geometric.faceforward.highp_vec3_fragment` (shard 79,
level high) and one `geometric.refract.highp_vec4_float_fragment` (shard 80,
level low). Every `texture.filtering.2d` case passes. The commit message of
this slice gives the comparison with the f2538b20 slices of the same shards.

## Where the numbers come from

`cases.tsv` (`slices.py cases`) is the per-case result and `times.tsv` the
per-shard time, level and counts; they are not copied into any document.

Record (gitignored): `records/stm32mp257f-dk/20261223-0540-gles2-targeted-f1a37b23/`
(`cases.txt`, `shards/`, `run/shard-NNNN/<date>-shard-NNNN-<image>/` with
`INDEX.txt`, `meta.txt`, `console.raw`, `console.txt`, the raw
`shard-NNNN.log`, the sweep outputs and the serial tool's replies under
`serial/`).

Session window: 2026-12-23 05:38 to 06:24 UTC (host clock).
