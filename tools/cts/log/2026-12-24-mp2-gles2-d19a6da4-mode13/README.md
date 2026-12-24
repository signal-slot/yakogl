<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 vertex-stage cases under lane-z knob modes 0, 4 and 13 at d19a6da4, four boots per mode, with each boot's lane-z level

Plan #443, item dk-mode13-session (ROADMAP stage 5, issues #7 and #1281).
22 vertex-stage cases ran in one session on twelve boots of the DK, the
three modes alternating (0, 4, 13, 0, 4, 13, ...), from three images built
from the origin/main tip `d19a6da4`, which has lane-z knob mode 13
(`vs-out-split`, `9fee1f507`). Every image reads its boot's lane-z level
before the first case. Measured on the STM32MP257F-DK.

The cases:
- the 8 that passed at f2538b20 and failed in the 7d917455 sweep:
  `sequence.side_effects.{lowp,mediump,highp}_vec4_vertex`,
  `..._vec4_ivec4_bvec4_vertex` and
  `angle_and_trigonometry.acos.{mediump,highp}_vec4_vertex`;
- the other vertex-stage Fails of that sweep (its `cases.tsv` under
  `../2026-12-23-mp2-gles2-7d917455-shards*`):
  `matrix.mul.dynamic_{lowp,mediump,highp}_vec4_mat4_vertex` and
  `geometric.faceforward.highp_vec3_vertex`;
- the controls `asin.{mediump,highp}_vec4_vertex`,
  `acos.{mediump,highp}_vec3_vertex` and the six
  `sequence.no_side_effects.*_vec4*_vertex`.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `d19a6da4` (`d19a6da49be51b5b329e81d18f1a3b102e801774`), the images' tree (`sample: build tree=d19a6da49` in each console) and the runner's checkout (`build d19a6da49` in each log's first runner line), a clean worktree |
| Stage 1 | the DK's own: VK-GL-CTS `93bca01`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-24 |
| Images | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- -DYAKOGL_WERROR=ON -DDEQP_SRC=<stage 1>/cts -DDEQP_BUILD=<stage 1>/build '-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"' -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf -DCONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y -DCONFIG_DEQP_MP2_LANE_Z_MODE=<0, 4, 13>` (with `-DZEPHYR_MODULES`, `-DYAKOGL_DIR` as `board-stage.sh`'s `dk_build` passes them; Zephyr `af17c0c8`, SDK 1.0.1). `zephyr.bin` 11,279,512 bytes each, sha256 mode 0 `adde5ca4e34c33a748475cb1963d118a23c0b8de2878a30c753072a00691c788`, mode 4 `bf793b426a037e6021a662a6968134a50dc51c5cd76b4b5349ac9ff8cdc981fa`, mode 13 `e3d17bf8ed4f0f86dd8c24c2dfa72ebda7e8c8e785f4e2c9890c0e4b3642c0d9` (the same bytes in three separate builds on two machines). `.config`: `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y`, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`, `CONFIG_DEQP_MP2_LANE_Z_KNOB=y` for modes 4 and 13, `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y`, no `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET` |
| Case slot | one shard of the 22 cases (`mp2-deqp-sweep.sh --case-list`); slot image sha256 (the runner line's prefix) mode 0 `2b7af0b4fc681503`, mode 4 `63d2cfe1ac502d99`, mode 13 `a0e9063e03a89f77` |

## How it was run (2026-12-24)

`tools/board-stm32mp2.sh status` read `install: absent` at the start (a
task before this one had uninstalled the hook), so `install` ran first
(`install: ok`, `stock boot files: unchanged since install`); after the last
boot `uninstall` put the card's environment back as it was found
(`install: absent`, `left behind: nothing recorded`). Each boot, in order
round 1..4 and modes 0, 4, 13 within a round:

    MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=700 BOARD_HOST=<from the lease> \
    MP2_RAMLOG_CONFIG=<image>/zephyr/.config \
    tools/cts/mp2-deqp-sweep.sh --case-list <the 22 cases> <image>/zephyr/zephyr.bin <out>

Every run is a warm boot (Linux reboot into the one-shot), blind, its
console read back from raw card sectors. Every run's sources line:
`console_source=sdlog sdlog=ok row_eligible=yes sdlog_lost=-`; no run was
retried. `boot<round>-mode<m>.log` is that run's shard log (the runner's
output, then the console to `mp2: sdlog wrote 2048 sectors at 10485760`);
host paths were replaced (`<workspace>`, `<run>`) and control bytes written
as `\xNN`; `mp2-log-redact-check.sh` on this directory: clean. `cases.tsv`
keeps every boot apart: one line per case and boot, named
`<case> lane_z=<mode>@<round>`, its detail the boot's level.

## Verdicts

```
board-stm32mp2.sh stm32mp257f-dk boot1-mode0 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk boot1-mode4 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk boot1-mode13 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk boot2-mode0 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk boot2-mode4 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk boot2-mode13 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk boot3-mode0 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk boot3-mode4 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk boot3-mode13 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=44s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk boot4-mode0 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk boot4-mode4 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000002,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk boot4-mode13 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```

`verdict=failed` is the image's own `deqp: FAIL` (a Fail among the 22);
the two `verdict=done` boots are the two `low` boots, where all 22 passed.

## Per case, mode and boot

`boot level` is the `deqp: lane-z level=` line, drawn with the z/w split
off before the mode is set; `level under mode` is the level field of the
`deqp: lane-z mode=<m> was=0 ...` line (the same frame under the mode; mode
0 sets nothing and prints none). P Pass, F Fail. The column `m<mode>/b<round>`.

|case|m0/b1|m4/b1|m13/b1|m0/b2|m4/b2|m13/b2|m0/b3|m4/b3|m13/b3|m0/b4|m4/b4|m13/b4|
|---|---|---|---|---|---|---|---|---|---|---|---|---|
|boot level|high|high|exact|high|high|high|exact|low|high|high|high|low|
|level under mode|-|exact|exact|-|exact|exact|-|exact|exact|-|exact|exact|
|`matrix.mul.dynamic_highp_vec4_mat4_vertex`|F|F|P|F|F|F|P|P|F|F|F|P|
|`matrix.mul.dynamic_lowp_vec4_mat4_vertex`|F|F|P|F|F|F|P|P|F|F|F|P|
|`matrix.mul.dynamic_mediump_vec4_mat4_vertex`|F|F|P|F|F|F|P|P|F|F|F|P|
|`angle_and_trigonometry.acos.highp_vec3_vertex`|P|P|P|P|P|P|P|P|P|P|P|P|
|`angle_and_trigonometry.acos.highp_vec4_vertex`|F|P|P|F|P|P|P|P|P|F|P|P|
|`angle_and_trigonometry.acos.mediump_vec3_vertex`|P|P|P|P|P|P|P|P|P|P|P|P|
|`angle_and_trigonometry.acos.mediump_vec4_vertex`|F|P|P|F|P|P|P|P|P|F|P|P|
|`angle_and_trigonometry.asin.highp_vec4_vertex`|P|P|P|P|P|P|P|P|P|P|P|P|
|`angle_and_trigonometry.asin.mediump_vec4_vertex`|P|P|P|P|P|P|P|P|P|P|P|P|
|`geometric.faceforward.highp_vec3_vertex`|F|F|F|F|F|F|F|P|F|F|F|P|
|`sequence.no_side_effects.highp_vec4_ivec4_bvec4_vertex`|P|P|P|P|P|P|P|P|P|P|P|P|
|`sequence.no_side_effects.highp_vec4_vertex`|P|P|P|P|P|P|P|P|P|P|P|P|
|`sequence.no_side_effects.lowp_vec4_ivec4_bvec4_vertex`|P|P|P|P|P|P|P|P|P|P|P|P|
|`sequence.no_side_effects.lowp_vec4_vertex`|P|P|P|P|P|P|P|P|P|P|P|P|
|`sequence.no_side_effects.mediump_vec4_ivec4_bvec4_vertex`|P|P|P|P|P|P|P|P|P|P|P|P|
|`sequence.no_side_effects.mediump_vec4_vertex`|P|P|P|P|P|P|P|P|P|P|P|P|
|`sequence.side_effects.highp_vec4_ivec4_bvec4_vertex`|F|F|P|F|F|P|P|P|P|F|F|P|
|`sequence.side_effects.highp_vec4_vertex`|F|F|P|F|F|P|P|P|P|F|F|P|
|`sequence.side_effects.lowp_vec4_ivec4_bvec4_vertex`|F|F|P|F|F|P|P|P|P|F|F|P|
|`sequence.side_effects.lowp_vec4_vertex`|F|F|P|F|F|P|P|P|P|F|F|P|
|`sequence.side_effects.mediump_vec4_ivec4_bvec4_vertex`|F|F|P|F|F|P|P|P|P|F|F|P|
|`sequence.side_effects.mediump_vec4_vertex`|F|F|P|F|F|P|P|P|P|F|F|P|

- `sequence.side_effects.*_vec4*_vertex` (6): under modes 0 and 4 they fail
  on every `high` boot (six of six) and pass on the `exact` and `low` boots;
  modes 0 and 4 read the same here. Under mode 13 they pass on all four
  boots, `high` ones included. So their Fail at 7d917455 follows the boot
  level, not a code change between f2538b20 and 7d917455, and mode 13 clears
  it.
- `acos.{mediump,highp}_vec4_vertex`: under mode 0 they fail on the three
  `high` boots and pass on the `exact` boot; under modes 4 and 13 they pass
  on every boot, `high` ones included. Here the mode makes the difference at
  the same level, which the level does not explain.
- `matrix.mul.dynamic_*_vec4_mat4_vertex`: fail on every `high` boot in all
  three modes and pass on every `exact` and `low` boot: the level alone.
- `faceforward.highp_vec3_vertex`: passes only on the two `low` boots (mode
  4 and mode 13); fails on `high` and `exact` boots in every mode.
- The ten controls pass on all twelve boots.
