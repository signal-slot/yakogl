<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK alpha mipmap-generate family over 10 boots at 762bddf0

Plan #443 item dk-alpha-boots (ROADMAP stage 5, issues #7 and #1281): the
alpha mipmap-generate family and its control, the same seven cases on ten
separate boots of the DK, each boot's lane-z level read before the first
case, under the ST profile's default compile at this commit (the FS mul/mad
z/w split on, no lane-z knob mode set). Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `762bddf0` (`762bddf0a6badf6762f1e96513dc614dfcc7f9d4`), the image's tree and the runner's checkout (`build 762bddf0a` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-23 |
| Image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- -DZEPHYR_MODULES=... -DYAKOGL_DIR=... -DYAKOGL_WERROR=ON -DDEQP_SRC=<stage 1>/cts -DDEQP_BUILD=<stage 1>/build '-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"' -DCONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y` (the DK deqp stage's build line without the tree table, plus the level test knob): `zephyr.bin` 11,233,832 bytes, sha256 `285a6bbd7627ba596f29f54532d9c00b361fe859f86f151bb23b227e8776f897`, Zephyr build `af17c0c8aa2a`, `gc_wdog_arm: armed` present |
| Knobs | `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y` (board conf), `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y` (test knob: only the level draw is compiled unsplit), `CONFIG_DEQP_MP2_LANE_Z_MODE=0` (the cases keep the default compile), `CONFIG_DEQP_QUIET_STAMPS` off, `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600` |
| Case slot | `python3 -I tools/cts/mp2-deqp-slot.py write zephyr.bin --case-list cases.txt -o slot.bin`: filter 415 bytes, 7 patterns, slot image sha256 `7f2ce7b669df702644a6c459fb152194300e35bffd61e9606473ac29e74f6e21` (the `image sha256` of every runner line) |
| Cases | `dEQP-GLES2.functional.texture.mipmap.2d.generate.{a8,la88,rgba4444,rgba8888}_fastest`, `dEQP-GLES2.functional.texture.mipmap.cube.generate.a8_fastest`, `dEQP-GLES2.functional.texture.format.a8_2d_pot`, and `dEQP-GLES2.functional.texture.format.rgba8888_2d_pot` as the control; all seven in `tools/cts/gles2-mustpass.txt` |
| Runner bound | `RUN_BOUND=700` |

## How a boot was run (2026-12-23)

The A35 console was held by the farm's serial tool, so each boot ran blind:

1. `MP2_NO_CONSOLE=1 RUN_BOUND=700 tools/board-stm32mp2.sh run slot.bin run/boot-NN boot-NN`
   (`BOARD_HOST` from the lease), boot 01 to boot 10 one after another.
   Each run is its own boot: the runner arms the one-shot, reboots ST's
   Linux, U-Boot loads the image, the image ends with PSCI SYSTEM_RESET and
   the board boots back into ST's Linux.
2. After each run the image's own output was read from the serial tool with
   `serial_expect`/`serial_read` (from `*** Booting Zephyr OS build` to the
   layer's `mp2: board: run over: PSCI SYSTEM_RESET at <n> ms` line), CRs
   dropped, and handed to `tools/board-stm32mp2.sh judge <rundir> <excerpt>`,
   which writes the run's `console.txt` and prints the verdict line.
   The TF-A, U-Boot, the gc_power bring-up lines before the Zephyr banner and
   ST's Linux boot are not kept (about 95 KB a boot, none of it read by
   `judge` or by this record).
3. `boot-NN.log` is the runner's output, then the `judge` output, then that
   `console.txt`. Host paths are written `<run>`, `<rundir>`; the runner had
   already replaced the ssh host. The ssh client's post-quantum warning lines
   were dropped.

The runner's U-Boot hook was already installed (`status`: `install: ok`,
`left behind: nothing recorded`, stock boot files unchanged since install,
`/boot/yakogl` holding only `backup` before and after the session).

The reset device (`stlink-nrst` through the board's ST-LINK) was not used:
the ST-LINK is not attached to the task machine this session ran on, so the
boots are the runner's own reboot cycle (a software reset through ST's
Linux and the image's PSCI SYSTEM_RESET), not NRST pulses or power cycles.

## Per boot: the level line and the seven verdicts

| boot | lane-z level line | a8_2d_pot | rgba8888_2d_pot | 2d a8 | 2d la88 | 2d rgba4444 | 2d rgba8888 | cube a8 |
|---|---|---|---|---|---|---|---|---|
| 01 | `level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none` | Pass | Pass | Pass | Pass | Pass | Pass | QualityWarning |
| 02 | `level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none` | Pass | Pass | Pass | Pass | Pass | Pass | QualityWarning |
| 03 | `level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none` | Pass | Pass | Pass | Pass | Pass | Pass | QualityWarning |
| 04 | `level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none` | Pass | Pass | Pass | Pass | Pass | Pass | QualityWarning |
| 05 | `level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none` | Pass | Pass | Pass | Pass | Pass | Pass | QualityWarning |
| 06 | `level=low texel=0x80808080 even=1984/64/0/0 odd=64/1984/0/0 alpha=none` | Pass | Pass | Pass | Pass | Pass | Pass | QualityWarning |
| 07 | `level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none` | Pass | Pass | Pass | Pass | Pass | Pass | QualityWarning |
| 08 | `level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none` | Pass | Pass | Pass | Pass | Pass | Pass | QualityWarning |
| 09 | `level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none` | Pass | Pass | Pass | Pass | Pass | Pass | QualityWarning |
| 10 | `level=high texel=0x80808080 even=1984/0/64/0 odd=64/0/1984/0 alpha=none` | Pass | Pass | Pass | Pass | Pass | Pass | QualityWarning |

Every boot printed `deqp: lane-z mode=0` after the level line. The cube a8
case's message is `QualityWarning (Low-quality method used)` on every boot.
The `rgba4444` case prints `I: yakogl/vivante: the GPU made the 7-level chain
of a 64x64 texture: glGenerateMipmap filters nothing` on every boot.

## Verdicts

One line per boot, as `judge` printed it:

```
board-stm32mp2.sh stm32mp257f-dk boot-01 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk boot-02 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=45s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk boot-03 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk boot-04 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=44s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk boot-05 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk boot-06 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk boot-07 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=45s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk boot-08 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk boot-09 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=44s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk boot-10 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=external
```

## Resets and span

No GPU reset or recovery line in any boot's image output; every run
returned to ST's Linux (`back=1`). Session window: 2026-12-23 07:18 to 07:35
(host clock, UTC); each boot's return time is its `back_after`.
