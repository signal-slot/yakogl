<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# mp2_powercycle_loop

Is the STM32MP257F-DK's lane-z level decided at each GPU power-on, or once
per SoC boot (issues #7 and #1281)? `../mp2_bootstate_sweep` power-cycles
the GPU twice per boot, and all 4 boots it saw came up at the high level.
This probe repeats the GPU's SCMI power cycle N times in one boot and
prints the level after each. It does not run on the board by itself: a DK
session builds and runs it.

## Sources

Like mp2_bootstate_sweep, the probe shares `../mp2_bootstate`'s sources and
configuration and does not edit them:

- `src/main.c` compiles `../mp2_bootstate/src/main.c` whole, its `main()`
  renamed and never called, and uses its readers, GL helpers and power
  cycle (`sweep_cycle`: `yd_mp2_gpu_power_off`, then
  `yd_mp2_gpu_power_on_level` at the level the boot set).
- `prj.conf` is read after mp2_bootstate's and adds the driver's re-init
  entry `gc_reinit` (`CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP=y`).
- `Kconfig` adds the probe's two options below and sources mp2_bootstate's.

## Options

- `CONFIG_MP2_POWERCYCLE_LOOP_CYCLES` (default 16): the power cycles.
- `CONFIG_MP2_POWERCYCLE_LOOP_REPEATS` (default 3): frames of each of the
  three draws after each cycle.

The flop-reset job has no option of the probe's own. The board option
`CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET` (lib/board/stm32mp2/Kconfig, default
y) decides it: by default the ring init after each power-on first runs the
PPU flop-reset job. Add `-DCONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=n` to the
build line below for an image with the job off.

## Build

```
root=$PWD
mods=$(PATH="$ZEPHYR_WS/.venv/bin:$PATH" tools/cts/zephyr-modules.sh "$ZEPHYR_WS")
(cd "$ZEPHYR_WS" && PATH="$ZEPHYR_WS/.venv/bin:$PATH" ZEPHYR_BASE="$ZEPHYR_WS/zephyr" \
  west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 \
    -d "$root/build/zephyr-werror/mp2_powercycle_loop" \
    "$root/tools/probes/stm32mp257f_dk/mp2_powercycle_loop" -- \
    "-DZEPHYR_MODULES=$mods" "-DYAKOGL_DIR=$root" -DYAKOGL_WERROR=ON \
    -DCONFIG_MP2_POWERCYCLE_LOOP_CYCLES=16)
```

## What it prints

One line before the first cycle (the boot's own state), then one per cycle:

```
mp2_powercycle_loop: boot rc 0 level high blue 0x5a exact 0 low 0 high 12288 other 0 lane 0/0/12288/0 set 800000000 found 800000000 pd on flop off
mp2_powercycle_loop: cycle <i> rc <errno> level <w> blue <b> exact <e> low <l> high <h> other <o> lane <r>/<g>/<b>/<a> set <Hz> found <Hz> pd <p> flop <f>
```

(The first line's numbers are made up to show the shape. Board runs of the
image, as it was at the time, are recorded in
`tools/cts/log/2026-12-23-mp2-gltest-820b658f-lanezab/`.)

- `cycle <i>`: 1 to N. `rc`: 0, or the errno of the power cycle or draw.
- `level`: `none` (every blue read exact), `low` (x1.3125), `high`
  (x1.875), `other` (a read in none of those, or low and high mixed),
  `n/a` (the cycle or a draw failed).
- `blue`: the blue byte of the mul draw's centre pixel (`0x30` exact,
  `0x3f` low, `0x5a` high), `n/a` on a failure.
- `exact low high other`: blue reads over the three variants (mul, mad,
  vary) and all repeats, each of 64x64 pixels; they sum to 3 x repeats x
  4096.
- `lane r/g/b/a`: reads off the variant's want by more than 1 in each lane,
  the alpha lane too (a lane-z fault makes b non-zero).
- `set`, `found`: the SCMI performance level set by the cycle and the one
  found before it, Hz. `pd`: the SCMI power domain state at the boot's
  reading (`n/a` unless the boot layer read it). `flop`: whether the image
  runs the flop reset.

After the last cycle:

```
mp2_powercycle_loop: summary cycles <N> ok <n> failed <n> low <n> high <n> none <n> other <n> flop <on|off>
mp2_powercycle_loop: PASS: <n> cycles
```

The summary counts the cycles only, not the `boot` line. A failed cycle
(`rc` not 0) ends the loop and the lines end `mp2_powercycle_loop: FAIL:
<step> <err>`. Then the board layer resets to Linux.

The whole line prefix `mp2_powercycle_loop: cycle ` is the one a reader
greps; fields are `name value` pairs separated by single spaces.
