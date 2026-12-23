<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK lane-z mode 12 against mode 0 on the residual arithmetic dEQP-GLES2 cases at 32cf2fe3

Plan #443 item dk-mode12-session (ROADMAP stage 5, issues #7 and #1281):
two dEQP-GLES2 images from one origin/main commit, one with the lane-z knob
off (`CONFIG_DEQP_MP2_LANE_Z_MODE=0`, the ST profile's default compile: the
FS and VS mul/mad z/w splits) and one with knob mode 12 (`dp-mul-mad`,
r1-h1-knob: mode 11, and every FS and VS `dp3`/`dp4` computed as a `mul`/`mad`
chain in lane x). The same 82 cases ran on five separate boots of each image,
the images alternating, each boot's lane-z level read before the first case.
Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `32cf2fe3` (`32cf2fe3b54f2a8dd41f7e409f41d22fd6d77cd3`), the images' tree and the runner's checkout (`build 32cf2fe3b` in each log's first runner line). It holds r1-h1-knob's mode 12 (`496eb696e`, `src/core/gpu/vivante/knobs_lane_z.rs`) and the VS split default (`326b51bdf`) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-23 for this session |
| Images | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- -DZEPHYR_MODULES=... -DYAKOGL_DIR=... -DYAKOGL_WERROR=ON -DDEQP_SRC=<stage 1>/cts -DDEQP_BUILD=<stage 1>/build '-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"' -DCONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y -DCONFIG_DEQP_MP2_LANE_Z_MODE=<0 or 12>`, Zephyr build `af17c0c8aa2a`. Mode 0: `zephyr.bin` 11,246,736 bytes, sha256 `b2c2715e6145f5ad07fc991106ce079a4f42897a96c3778731fbddad2e8517b3`. Mode 12: 11,250,832 bytes, sha256 `c34b3b8557bb49c5e71826c031f006f09732202c4d8e9a2af5e825fe890011c2` |
| Knobs | both: `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y` (board conf), `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y` (the level draw alone is compiled unsplit), `CONFIG_DEQP_QUIET_STAMPS` off, `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`. Mode 0: `CONFIG_DEQP_MP2_LANE_Z_MODE=0`. Mode 12: `CONFIG_DEQP_MP2_LANE_Z_MODE=12`, `CONFIG_DEQP_MP2_LANE_Z_KNOB=y` |
| Case slot | `python3 -I tools/cts/mp2-deqp-slot.py write zephyr.bin --case-list cases.txt -o slot-m<N>.bin`: filter 4,459 bytes, 52 patterns, room 16,383; slot image sha256 mode 0 `73ab7de789cd0896cccbccd0b1677ccee68ecbd5071b4b2204eeccf129191397`, mode 12 `165ff8d303414c591f1064819d6dca21a1d6fefb9ecfad63bf2a725b89eec672` (the `image sha256` of each runner line) |
| Cases | the filter line of each console (`deqp: case filter '...'`): the six `constant_expressions.builtin_functions.geometric.{dot,length,distance}_{vec3,vec4}_fragment`, `matrix.mul.{const,dynamic,uniform}_*_vec4_mat4_fragment` (eight), `matrix.mul.dynamic_*_vec4_mat4_vertex` (three), `matrix.mul.dynamic_highp_vec3_mat3_fragment`, `operator.geometric.refract.*` and `operator.geometric.faceforward.*` (both stages, every precision and type), the eight `indexing.vector_subscript.*_direct_read_fragment` that failed at f2538b20, and the vertex `operator.common_functions.mod` (eight), `smoothstep` (twelve) and `operator.exponential.log` (four) vec3/vec4 cases that failed in the f1a37b23 slice (shards 76-78); names from the f2538b20 and f1a37b23 slices' `cases.tsv`. 82 cases once the two patterns are expanded |
| Runner bound | `RUN_BOUND=700` |

## How a boot was run (2026-12-23)

The A35 console was held by the farm's serial tool (the leased console), so
each boot ran blind and was judged afterwards, as in the 762bddf0
alphaboots slice:

1. `MP2_NO_CONSOLE=1 RUN_BOUND=700 tools/board-stm32mp2.sh run slot-m<N>.bin run/<name> <name>`
   (`BOARD_HOST` from the lease), in the order m0-boot-01, m12-boot-01,
   m0-boot-02, m12-boot-02, ... m12-boot-05. Each run is its own boot: the
   runner arms the one-shot, reboots ST's Linux, U-Boot loads the image, the
   image ends with PSCI SYSTEM_RESET and the board boots back into ST's Linux.
2. After each run one `serial_read` from the console offset before the run
   (`truncated` false, `more` false: the whole cycle in one reply) was
   unescaped with `python3 -I tools/console_unescape.py --json --since <offset>`,
   CRs dropped, and the image's own lines (from `*** Booting Zephyr` to the
   layer's `mp2: board: run over: PSCI SYSTEM_RESET at <n> ms` line) handed to
   `tools/board-stm32mp2.sh judge <rundir> <excerpt>`, which writes the run's
   `console.txt` and prints the verdict line.
3. `<name>.log` is the runner's output, then the `judge` output, then that
   `console.txt` (byte for byte). Host paths are written `<run>` and
   `<rundir>`; the runner had already replaced the ssh host. The ssh
   client's post-quantum warning lines were dropped. TF-A, U-Boot, the
   gc_power bring-up lines before the Zephyr banner and ST's Linux boot are
   not kept (none of it read by `judge` or by this record).

The runner's U-Boot hook was installed before and after (`status`:
`install: ok`, `left behind: nothing recorded`, stock boot files unchanged
since install, `/boot/yakogl` holding only `backup` afterwards). The reset
device was not used: the boots are the runner's own reboot cycle (a software
reset through ST's Linux and the image's PSCI SYSTEM_RESET).

## Each boot's level lines, as the board printed them

`m0-boot-01`:

```
deqp: lane-z level=low texel=0x80808080 even=1984/64/0/0 odd=64/1984/0/0 alpha=none
deqp: lane-z mode=0
```

`m0-boot-02`:

```
deqp: lane-z level=low texel=0x80808080 even=1984/64/0/0 odd=64/1984/0/0 alpha=none
deqp: lane-z mode=0
```

`m0-boot-03`:

```
deqp: lane-z level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none
deqp: lane-z mode=0
```

`m0-boot-04`:

```
deqp: lane-z level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none
deqp: lane-z mode=0
```

`m0-boot-05`:

```
deqp: lane-z level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none
deqp: lane-z mode=0
```

`m12-boot-01`:

```
deqp: lane-z level=low texel=0x80808080 even=1984/64/0/0 odd=64/1984/0/0 alpha=none
deqp: lane-z mode=12 was=0 level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none
```

`m12-boot-02`:

```
deqp: lane-z level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none
deqp: lane-z mode=12 was=0 level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none
```

`m12-boot-03`:

```
deqp: lane-z level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none
deqp: lane-z mode=12 was=0 level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none
```

`m12-boot-04`:

```
deqp: lane-z level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none
deqp: lane-z mode=12 was=0 level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none
```

`m12-boot-05`:

```
deqp: lane-z level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none
deqp: lane-z mode=12 was=0 level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none
```

Every mode-12 boot prints the second line with `was=0` and the texel frame
drawn again under mode 12: `level=exact` on every boot, low and high alike.

## Per case: mode 0 against mode 12, each boot with its level

`m0 b1 low` is boot m0-boot-01, whose level line read `low`. Every case
gave a result on every boot (`deqp: summary: 82 cases begun, 82 with a
result, 0 without` in each console); a Fail's message is in the console.

| case (dEQP-GLES2.functional.shaders.) | m0 b1 low | m0 b2 low | m0 b3 high | m0 b4 high | m0 b5 high | m12 b1 low | m12 b2 high | m12 b3 high | m12 b4 high | m12 b5 high |
|---|---|---|---|---|---|---|---|---|---|---|
| constant_expressions.builtin_functions.geometric.distance_vec3_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| constant_expressions.builtin_functions.geometric.distance_vec4_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| constant_expressions.builtin_functions.geometric.dot_vec3_fragment | Fail | Fail | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| constant_expressions.builtin_functions.geometric.dot_vec4_fragment | Fail | Fail | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| constant_expressions.builtin_functions.geometric.length_vec3_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| constant_expressions.builtin_functions.geometric.length_vec4_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| indexing.vector_subscript.vec3_component_write_direct_read_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| indexing.vector_subscript.vec3_dynamic_loop_subscript_write_direct_read_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| indexing.vector_subscript.vec3_dynamic_subscript_write_direct_read_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| indexing.vector_subscript.vec3_static_loop_subscript_write_direct_read_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| indexing.vector_subscript.vec4_component_write_direct_read_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| indexing.vector_subscript.vec4_dynamic_loop_subscript_write_direct_read_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| indexing.vector_subscript.vec4_dynamic_subscript_write_direct_read_fragment | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| indexing.vector_subscript.vec4_static_subscript_write_direct_read_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| matrix.mul.const_highp_vec4_mat4_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| matrix.mul.const_mediump_vec4_mat4_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| matrix.mul.dynamic_highp_vec3_mat3_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| matrix.mul.dynamic_highp_vec4_mat4_fragment | Fail | Fail | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| matrix.mul.dynamic_highp_vec4_mat4_vertex | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| matrix.mul.dynamic_lowp_vec4_mat4_fragment | Fail | Fail | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| matrix.mul.dynamic_lowp_vec4_mat4_vertex | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| matrix.mul.dynamic_mediump_vec4_mat4_fragment | Pass | Fail | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| matrix.mul.dynamic_mediump_vec4_mat4_vertex | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| matrix.mul.uniform_highp_vec4_mat4_fragment | Pass | Pass | Pass | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| matrix.mul.uniform_lowp_vec4_mat4_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| matrix.mul.uniform_mediump_vec4_mat4_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.mod.highp_vec3_float_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.mod.highp_vec3_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.mod.highp_vec4_float_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.mod.highp_vec4_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.mod.mediump_vec3_float_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.mod.mediump_vec3_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.mod.mediump_vec4_float_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.mod.mediump_vec4_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.smoothstep.highp_float_vec3_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.smoothstep.highp_float_vec4_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.smoothstep.highp_vec3_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.smoothstep.highp_vec4_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.smoothstep.lowp_float_vec3_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.smoothstep.lowp_float_vec4_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.smoothstep.lowp_vec3_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.smoothstep.lowp_vec4_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.smoothstep.mediump_float_vec3_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.smoothstep.mediump_float_vec4_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.smoothstep.mediump_vec3_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.common_functions.smoothstep.mediump_vec4_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.exponential.log.highp_vec3_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.exponential.log.highp_vec4_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.exponential.log.mediump_vec3_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.exponential.log.mediump_vec4_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.highp_float_fragment | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.highp_float_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.highp_vec2_fragment | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.highp_vec2_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.highp_vec3_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.highp_vec3_vertex | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.highp_vec4_fragment | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.highp_vec4_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.mediump_float_fragment | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.mediump_float_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.mediump_vec2_fragment | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.mediump_vec2_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.mediump_vec3_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.mediump_vec3_vertex | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.mediump_vec4_fragment | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.faceforward.mediump_vec4_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.highp_float_float_fragment | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.highp_float_float_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.highp_vec2_float_fragment | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.highp_vec2_float_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.highp_vec3_float_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.highp_vec3_float_vertex | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.highp_vec4_float_fragment | Fail | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.highp_vec4_float_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.mediump_float_float_fragment | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.mediump_float_float_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.mediump_vec2_float_fragment | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.mediump_vec2_float_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.mediump_vec3_float_fragment | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.mediump_vec3_float_vertex | Pass | Pass | Fail | Fail | Fail | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.mediump_vec4_float_fragment | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |
| operator.geometric.refract.mediump_vec4_float_vertex | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass | Pass |

## Verdicts

One line per boot, as `judge` printed it:

```
board-stm32mp2.sh stm32mp257f-dk m0-boot-01 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk m0-boot-02 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk m0-boot-03 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk m0-boot-04 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk m0-boot-05 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk m12-boot-01 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk m12-boot-02 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk m12-boot-03 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk m12-boot-04 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk m12-boot-05 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000001,00000000,00000000 console=external
```

`verdict=failed` is a boot with at least one `Fail` case. Every boot was
`complete`; no boot reached the lifetime.

## Resets and span

No GPU reset or recovery line in any boot's image output; every run
returned to ST's Linux (`back=1`). Session window: 2026-12-23 17:22 to 17:41
(host clock, UTC); each boot's return time is its `back_after`.

Record (gitignored, on the task machine): `records/`-style run directories
`run/<name>/<date>-<name>-<image>/` (`INDEX.txt`, `meta.txt`, `console.txt`)
and the serial tool's replies.
