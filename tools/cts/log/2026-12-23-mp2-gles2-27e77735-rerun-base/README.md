<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 27e77735: the mp2 gles2 families' shards, baseline arm, through the SD console channel

Plan #548, item dk-deqp-rerun (ROADMAP stage 5, issues #7 and #1281). The
shards that hold every Fail of the DK's whole tree at 7d917455 (families
`lanez-fs-arithmetic`, `lanez-fs-dynamic-indexing`, `lanez-vs-arithmetic` of
`tools/cts/mp2-gles2-families.txt`: shards 34, 46..48, 58..62, 79..82) and
the texture shards 118..120, rerun with the default compile as the control
of the flop-reset arm (`../2026-12-23-mp2-gles2-27e77735-rerun-mode7/`),
run in the same session, from the same commit. The cases compile as the
default build does; the image adds one test knob,
`CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`, so every shard prints its boot's
lane-z level (`variant=level-unsplit`, as the f1a37b23 targeted slice).
Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `27e77735` (`27e77735f63fb2477e8903e2befd1d6883c737a9`), the image's tree (`sample: build tree=27e77735f` in each console) and the runner's checkout (`build 27e77735f` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-23 |
| Image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- -DYAKOGL_WERROR=ON -DDEQP_SRC=<stage 1>/cts -DDEQP_BUILD=<stage 1>/build '-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"' -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf -DCONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y` (with `-DZEPHYR_MODULES`, `-DYAKOGL_DIR` as `board-stage.sh`'s `dk_build` passes them; Zephyr `af17c0c8`, SDK 1.0.1): `zephyr.bin` 11,250,832 bytes, sha256 `06ad9b1573d8c63dfdcc441a8482f997c22bf20bf72fba198412ef418e839aab`, footprint 168,857,600 bytes (the runner's line). `.config`: `CONFIG_DEQP_MP2_LANE_Z_MODE=0`, no `CONFIG_DEQP_MP2_COLOROUT_T1`, no `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET`, no `CONFIG_YAKOGL_STM32MP2_GC_SH_EU_CG_OFF`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y`; each console prints `gc_power: flop-reset off` and `deqp: colorout-t1 off` |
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

## Boot level and Fail per shard

`level` is the image's `deqp: lane-z level=` line (the boot's GPU power-on,
read before the first case).

| shard | level | Fail | failing cases (dEQP-GLES2.functional.) |
|---|---|---|---|
| 0034 | high | 6 | shaders.constant_expressions.builtin_functions.geometric.distance_vec3_fragment, shaders.constant_expressions.builtin_functions.geometric.distance_vec4_fragment, shaders.constant_expressions.builtin_functions.geometric.dot_vec3_fragment, shaders.constant_expressions.builtin_functions.geometric.dot_vec4_fragment, shaders.constant_expressions.builtin_functions.geometric.length_vec3_fragment, shaders.constant_expressions.builtin_functions.geometric.length_vec4_fragment |
| 0046 | high | 1 | shaders.indexing.vector_subscript.vec3_component_write_direct_read_fragment |
| 0047 | high | 6 | shaders.indexing.vector_subscript.vec3_dynamic_loop_subscript_write_direct_read_fragment, shaders.indexing.vector_subscript.vec3_dynamic_subscript_write_direct_read_fragment, shaders.indexing.vector_subscript.vec3_static_loop_subscript_write_direct_read_fragment, shaders.indexing.vector_subscript.vec4_component_write_direct_read_fragment, shaders.indexing.vector_subscript.vec4_dynamic_loop_subscript_write_direct_read_fragment, shaders.indexing.vector_subscript.vec4_static_loop_subscript_write_direct_read_fragment |
| 0048 | high | 1 | shaders.indexing.vector_subscript.vec4_static_subscript_write_direct_read_fragment |
| 0058 | low | 0 | - |
| 0059 | high | 8 | shaders.matrix.mul.const_mediump_vec4_mat4_fragment, shaders.matrix.mul.dynamic_highp_vec3_mat3_fragment, shaders.matrix.mul.dynamic_highp_vec4_mat4_fragment, shaders.matrix.mul.dynamic_highp_vec4_mat4_vertex, shaders.matrix.mul.dynamic_lowp_vec4_mat4_fragment, shaders.matrix.mul.dynamic_lowp_vec4_mat4_vertex, shaders.matrix.mul.dynamic_mediump_vec4_mat4_fragment, shaders.matrix.mul.dynamic_mediump_vec4_mat4_vertex |
| 0060 | low | 0 | - |
| 0061 | low | 0 | - |
| 0062 | high | 2 | shaders.operator.angle_and_trigonometry.acos.highp_vec4_vertex, shaders.operator.angle_and_trigonometry.acos.mediump_vec4_vertex |
| 0079 | low | 0 | - |
| 0080 | high | 6 | shaders.operator.geometric.faceforward.mediump_vec3_fragment, shaders.operator.geometric.faceforward.mediump_vec3_vertex, shaders.operator.geometric.refract.highp_vec3_float_fragment, shaders.operator.geometric.refract.highp_vec3_float_vertex, shaders.operator.geometric.refract.mediump_vec3_float_fragment, shaders.operator.geometric.refract.mediump_vec3_float_vertex |
| 0081 | high | 0 | - |
| 0082 | exact | 0 | - |
| 0118 | high | 0 | - |
| 0119 | low | 0 | - |
| 0120 | low | 0 | - |

Every Fail is on a boot that read `high` (not every high boot fails: 81
and 118 pass); the low and exact boots pass all
their cases. Shard 82, which failed six vertex cases at 7d917455, read
`exact` here and passed them; 80, 59, 34 and 46..48 read `high` and failed.

## Verdicts

One line per shard, as the runner printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0046 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0058 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0060 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0061 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0062 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0081 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0082 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0118 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0119 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=75s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0120 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```
