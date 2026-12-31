<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# mp2_bootstate_sweep

The STM32MP257F-DK's lane-z level at each GPU state that one boot can be
stepped through (issues #7 and #1281). `../mp2_bootstate` reads the level
once per boot, and the level differs between boots. This probe keeps one
boot and changes one thing at a time: the RCC reset, the RCC clock gate,
the GC's module clock gating, and every SCMI performance level. At each
step it reads what mp2_bootstate reads and draws the lane-z level draw.

## Sources

The probe shares mp2_bootstate's sources and does not copy them:

- `src/main.c` compiles `../mp2_bootstate/src/main.c` in whole, with that
  file's `main()` renamed and never called. Its readers (`read_rcc`,
  `read_identity`, `read_controls`, `measure_clock`, `counter_clock`), its
  GL helpers (`program`, `draw_full`, `classify`, `level_word`) and its
  sweep's power cycle (`sweep_gpu`, `sweep_cycle`) are the ones used here.
- `CMakeLists.txt` reads `../mp2_bootstate/prj.conf` and then this
  directory's `prj.conf`, which only adds
  `CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP=y` and a 300 s lifetime.
- `Kconfig` sources `../mp2_bootstate/Kconfig` and adds
  `CONFIG_MP2_BOOTSTATE_SWEEP_REPEATS` (default 10).
- `boards/` includes mp2_bootstate's overlay.

mp2_bootstate's own image, its output and its `verdicts.py` are unchanged.

## Build

```
root=$PWD
mods=$(PATH="$ZEPHYR_WS/.venv/bin:$PATH" tools/cts/zephyr-modules.sh "$ZEPHYR_WS")
(cd "$ZEPHYR_WS" && PATH="$ZEPHYR_WS/.venv/bin:$PATH" ZEPHYR_BASE="$ZEPHYR_WS/zephyr" \
  west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 \
    -d "$root/build/zephyr-werror/mp2_bootstate_sweep" \
    "$root/tools/probes/stm32mp257f_dk/mp2_bootstate_sweep" -- \
    "-DZEPHYR_MODULES=$mods" "-DYAKOGL_DIR=$root" -DYAKOGL_WERROR=ON)
```

Run it from the repository root. It needs a west workspace in `ZEPHYR_WS`
(`tools/setup-gate-host.sh`) and the Zephyr SDK in `ZEPHYR_SDK_INSTALL_DIR`.
The image is `build/zephyr-werror/mp2_bootstate_sweep/zephyr/zephyr.bin`.
mp2_bootstate's `-DCONFIG_YAKOGL_STM32MP2_GPU_LEVEL_KHZ=<kHz>` works here
too: it sets the level of the boot's own power-on, which is step 0.

## Run

Run it on `resource:stm32mp257f-dk` with its console and reset resources,
through the runner. `BOARD_HOST` and `BOARD_UART` come from the farm's lease
and never go into a file:

```
tools/board-stm32mp2.sh run build/zephyr-werror/mp2_bootstate_sweep/zephyr/zephyr.bin \
  records/stm32mp257f-dk/<YYYYMMDD-HHMM>-bootstate-sweep-<sha8>-<n> mp2_bootstate_sweep
python3 -I tools/probes/stm32mp257f_dk/mp2_bootstate_sweep/verdicts.py \
  records/stm32mp257f-dk/<...>/console.log
```

Use one run directory per boot. The question is whether the level changes
within a boot, so a session runs the image over several boots, both
power-cycled and warm, as for mp2_bootstate.

## Steps

| step | action | what changes |
| --- | --- | --- |
| 0 | `boot` | nothing: the state the board layer's power-on left |
| 1 | `rcc-reset` | through `gc_reinit`: the core reset by RCC_GPUCFGR bit 0 alone (`yd_mp2_gpu_reset_idle`). The power domain and the level stay as they are |
| 2 | `rcc-gate` | through `gc_reinit`: with the reset held, the GPU kernel clock gate (RCC_GPUCFGR bit 1) is off for 10 us and then on; then the reset is pulsed as in step 1. If the gate does not read back off, the step fails with -EIO |
| 3 | `mcg=<b>` | PM_POWER_CONTROLS bit 0 (module clock gating) flipped from what `yd_gc_hw_init` left, written with the GPU idle |
| 4 | `mcg=<b>` | that bit set back |
| 5.. | `level:<Hz>` | through `gc_reinit`: each level DESCRIBE_LEVELS lists for performance domain 1 (up to 16), then the level the boot set, so the board ends where it started. Each is a power cycle (`yd_mp2_gpu_power_off`, the level set while the supply is off, `yd_mp2_gpu_power_on_level`), as mp2_bootstate's `CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP` does |

`gc_reinit` (`driver/drivers/gpu/gpu_vivante_gc_rust.c`) idles the GPU,
masks its interrupt, resets the core, runs the step's cycle, and then runs
`yd_gc_reset`, `yd_gc_hw_init`, the MMU and the ring again. When a re-init
fails, the GPU is left unusable, so the sweep stops at that step. If
DESCRIBE_LEVELS lists nothing, or the boot set no level, the level steps
are left out (`bootstate: step plan 0 levels ...`).

## What it prints

The board layer's `bootstate: ...` lines come first, as for mp2_bootstate,
then `mp2_bootstate_sweep: build <commit>, <n> WAITs, <n> repeats, lifetime
<n> ms`, the RCC and identity lines, and `bootstate: step plan <n> levels`.
Each step then prints:

1. `bootstate: step <n> <action>: begin`. For a re-init step, the cycle's
   lines follow (`bootstate: step rcc ...`, or the power cycle's `bootstate:
   sweep ...` SCMI and OP-TEE lines).
2. mp2_bootstate's readings: the `bootstate: ctl ...` lines, the register
   window read again as the `hw-init` point (`bootstate: regs hw-init ...`),
   `bootstate: gpu-clock ...` and `bootstate: gpu-counter ...`.
3. The lane-z level draw, every pixel of the 64x64 frame,
   `CONFIG_MP2_BOOTSTATE_SWEEP_REPEATS` times for each variant:

   | variant | fragment shader | want | blue exact / x1.3125 / x1.875 |
   | --- | --- | --- | --- |
   | `mul` | `vec4(u_c.xyz * 0.5, 1.0)` | `0xff303050` | 0x30 / 0x3f / 0x5a |
   | `mad` | `vec4(u_c.xyz * 0.5 + u_d.xyz, 1.0)` | `0xff404060` | 0x40 / 0x4f / 0x6a |
   | `vary` | `vec4(v_c.xyz * 0.5, 1.0)`, `v_c = u_c` in the vertex shader | `0xff303050` | 0x30 / 0x3f / 0x5a |

   Here `u_c = (0.625, 0.375, 0.375, 1)` and `u_d = (0.0625, 0.0625,
   0.0625, 0)`. The literal 0.5 in lane z is what the DK reads as 0.65625 or
   0.9375. The tolerance is +-1.
4. One line in mp2_bootstate's verdict format, with a step field in front
   and the counts after it:

```
bootstate: step=<n> action=<a> rc=<errno> level=<none|low|high|other|n/a> found=<Hz|n/a> set=<Hz|n/a> clk=<MHz|n/a> vgpu=<mV|n/a> pd_before=<on|off|n/a> regs=<hash|n/a> counter=<MHz|n/a> gpucfgr=<hex> pwrctl=<hex|n/a> fscale=<n|n/a> reps=<n> mul.even=<e>/<l>/<h>/<o> mul.odd=.. mad.even=.. mad.odd=.. vary.even=.. vary.odd=.. lane.even=<r>/<g>/<b>/<a> lane.odd=..
```

   - `<e>/<l>/<h>/<o>` counts the blue reads that are exact, x1.3125,
     x1.875 or other. They are summed over the repeats, separately for the
     even and the odd 2-pixel column pairs, so each adds up to reps x 2048.
   - `lane.*` counts, for each of R, G, B and A, the reads of every variant
     and repeat that are off the variant's want by more than 1.
   - `level` is mp2_bootstate's word over the three variants and both
     parities. It is `n/a` when nothing was drawn.
   - `found` and `set` give the level the GPU runs at: the boot's for steps
     0 to 4, and what the power-on read back for a level step.
   - `vgpu` and `pd_before` are the boot's firmware readings.
   - `regs` is the hw-init point's hash as read again at this step.

The last lines are `mp2_bootstate_sweep: PASS: <n> steps` (or
`mp2_bootstate_sweep: FAIL: <step> <err>`) and the layer's end line, `mp2:
mp2_bootstate_sweep done: PSCI SYSTEM_RESET at <n> ms`. Each step takes a
few seconds, most of it console output.

## Reading a log

`verdicts.py` turns one boot's console log into one line per step. Each
line also gives the level of the even and the odd column pairs alone. A
boot line follows. The values below show the shape only; no board has run
this image yet:

```
mp2_bootstate_sweep: step=0 action=boot rc=0 level=high even=high odd=high found=800000000 set=800000000 clk=800 counter=800 gpucfgr=0x00000006 pwrctl=0x00000000 fscale=64 regs=........ lane=even:0/0/20480/0,odd:0/0/20480/0
...
mp2_bootstate_sweep: boot result=pass steps=7 model=0x8000 rev=0x6205 customer=0x15 first=high differ=1
```

`differ` counts the drawn steps whose level is not the first step's.
`verdicts.py` recomputes each step's level from its counts. It exits 3 on
the probe's FAIL line or when a step does not hold: a level its counts do
not give, counts that do not add up, a non-zero rc, steps out of order, or
a PASS step count that differs from the step lines. It exits 1 when the log
stops early and 2 on a usage error. `verdicts_selftest.sh` feeds it canned
logs. It is the row `tools   mp2_bootstate_sweep verdicts.py on canned
consoles (offline)`, declared in that script's own header (`# gate-row:`,
`tools/check_rows.py`). The image row `zephyr  stm32mp257f_dk
mp2_bootstate_sweep image` is in `../check.rows`.
