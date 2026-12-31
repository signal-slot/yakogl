<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# mp2_bootstate

What sets the STM32MP257F-DK's lane-z level, read in one boot (issues #7
and #1281). On the DK, gl_test case 189's check 2 (`M * vec3(0.5)`, want
`0xff303050`) reads blue 0x3f (x1.3125) on some boots and 0x5a (x1.875) on
others, and check 3 (want `0xff402040`) reads 0x54 or 0x78. dEQP's
`texture.*` failures follow from the same fault (`u_colorScale.z = 1.0` read
as 1.3125 or 1.875). The probe reads, in one boot, what could differ
between such boots: the firmware's operating point and VDDGPU (H1), the real
GPU clock (H2), GPU state that a warm reset does not clear (H3, the register
window), and the level itself, which also covers leftover shader-core state (H4).

## Build

```
root=$PWD
mods=$(PATH="$ZEPHYR_WS/.venv/bin:$PATH" tools/cts/zephyr-modules.sh "$ZEPHYR_WS")
(cd "$ZEPHYR_WS" && PATH="$ZEPHYR_WS/.venv/bin:$PATH" ZEPHYR_BASE="$ZEPHYR_WS/zephyr" \
  west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 \
    -d "$root/build/zephyr-werror/mp2_bootstate" "$root/tools/probes/stm32mp257f_dk/mp2_bootstate" -- \
    "-DZEPHYR_MODULES=$mods" "-DYAKOGL_DIR=$root" -DYAKOGL_WERROR=ON)
```

Run it from the repository root, with a west workspace in `ZEPHYR_WS`
(`tools/setup-gate-host.sh`) and the Zephyr SDK in `ZEPHYR_SDK_INSTALL_DIR`.
The image is `build/zephyr-werror/mp2_bootstate/zephyr/zephyr.bin`. To set
a fixed GPU performance level instead of the one the boot left, add
`-DCONFIG_YAKOGL_STM32MP2_GPU_LEVEL_KHZ=<kHz>` (one of the
`fw perf domain 1 level[i]` values, which are in Hz, divided by 1000:
800000 or 900000). The board layer then sets that level
before it switches the GPU's power domain on. OP-TEE refuses a level change
while the supply is on, so a boot that finds the domain already on may be
refused (`gc_power: REFUSED power-on ...`, then a PSCI reset).

## Run

On `resource:stm32mp257f-dk` with its console and reset resources, through
the runner. `BOARD_HOST` and `BOARD_UART` come from the farm's lease and
never go into a file:

```
tools/board-stm32mp2.sh run build/zephyr-werror/mp2_bootstate/zephyr/zephyr.bin \
  records/stm32mp257f-dk/<YYYYMMDD-HHMM>-bootstate-<sha8>-<n> mp2_bootstate
```

Use one run directory per boot. The lane-z level changes between boots, so a
session runs the image over several boots, both power-cycled (through
`resource:stm32mp257f-dk-reset` before the run) and warm (the runner's own
reset into the image), and compares the `bootstate: verdict` lines and the
readings behind them. A run takes about 15 s after the image starts, most of
it console output. `CONFIG_YAKOGL_STM32MP2_LIFETIME_S` is 100.

## What it prints

The board layer (`CONFIG_YAKOGL_STM32MP2_BOOTSTATE`,
`driver/zephyr/lib/board/stm32mp2/bootstate_mp2.c`) prints these lines
before `main()`:

1. **Firmware state**, inside `gc_board_power_on` and before the power-on:
   `yd_mp2_gpu_fw_state` (`soc::stm32mp2::power::fw_state`) opens OP-TEE and
   sends only read messages. These are POWER_STATE_GET of power domain 0;
   for performance domain 1, PROTOCOL_ATTRIBUTES, DOMAIN_ATTRIBUTES,
   DESCRIBE_LEVELS, LIMITS_GET and LEVEL_GET; for every VOLTAGE domain, its
   name, CONFIG_GET and LEVEL_GET; and every CLOCK's name, with RATE_GET of
   those named like `gpu` or `pll3`. Each request is a `bootstate: scmi > `
   line before it is sent, and each reply a `bootstate: scmi < ` line. Each
   finding is a `bootstate: fw ...` line, and a failed query is a
   `bootstate: fw ! ...` line (the probe goes on). Then the usual
   `gc_power: ...` power-on lines follow, and `bootstate: power-on level
   found <Hz> set <Hz>`.
2. **Registers** (`bootstate_mp2.c`'s `documented` table, not the whole
   window: a word without a register can abort instead of answering
   `0xdeadde..`, as GPU+0x200 did, docs/notes/stm32mp257f-dk-lane-z.md
   section 6.5). Only offsets that are known to answer and that
   `driver/src/vivante/hw/state_hi.xml.h` (Mesa etnaviv's state_hi.xml)
   names: `VIVS_HI_*` 0x000..0x0e8 (including the cycle counters 0x078 and
   0x07c) and `VIVS_PM_*` 0x100..0x10c, read clean on the bootstate
   session's boots; above 0x1fc the words the driver itself reads on the DK:
   `VIVS_MMUv2_SEC_CONTROL` 0x388, `VIVS_MMUv2_AHB_CONTROL` 0x3a8 and the
   front end's `COMMAND_ADDRESS` 0x654, `DMA_DEBUG_STATE` 0x660,
   `DMA_ADDRESS` 0x664, `DMA_LOW` 0x668 and `DMA_HIGH` 0x66c. With
   `-DCONFIG_YAKOGL_STM32MP2_BOOTSTATE_UNCONFIRMED=y` the table adds the
   named configuration words above 0x1fc that no DK boot has read yet: the
   secure MMU's 0x38c..0x3a4, the memory controller's 0x414, 0x42c, 0x480,
   0x554, 0x558 and 0x55c (`MC_L2_CACHE_CONFIG`, which galcore writes and
   yakogl does not) and `FE_DMA_STATUS` 0x65c. If one of them aborts,
   `FAR_ELn` names it. The header names no per-core or shader-core register
   over MMIO.
   0x010, INTR_ACKNOWLEDGE, clears on read and is never read. They are read
   at three points: `rcc-release`
   (right after the power-on, from the driver's `gc_init_mark` IDENTIFY
   step), `reset` (after `yd_gc_reset`, `gc_init_mark` DONE) and `hw-init`
   (after `yd_gc_hw_init`, from `gc_render_mark`'s HW step in
   `gc_render_init`). Each point reads the list twice. Values that are not
   `0xdeadde..` are printed six to a line as `<off>=<value>`. A register the
   two reads disagree on is marked `~` and left out of the point's FNV-1a
   hash, which therefore compares what the boot left and not when it was
   read.

`src/main.c` then prints:

- **RCC** (`CONFIG_MP2_BOOTSTATE_RCC`, on by default; read-only), right
  after the build line: `RCC_GPUCFGR` (0x83C: bit 0 the reset, bit 1 the
  clock gate, bit 2 the gate in sleep), `RCC_MUXSELCFGR` (0x1000) and PLL3's
  seven configuration words (`RCC_PLL3CFGR1` at 0x1338: PLL4CFGR1 0x1360 less one 0x28 stride; no STM32MP25 RCC header is in the tree, so the printed words are the check), then PLL3's fields
  and its output worked out for each reference the DK has:
  `bootstate: rcc pll3-khz hse <kHz> hsi <kHz>`. The GPU's kernel clock
  `ck_ker_gpu` is a gate on `RCC_GPUCFGR` fed by `ck_pll3` directly, with no
  flexgen channel (OP-TEE 4.0.0-stm32mp-r3.1, `clk-stm32mp25.c:652`,
  `:4165`; docs/notes/pre-study-stm32mp257f-dk.md, Q3). Which `MUXSEL` field
  is PLL3's is not decoded; the measured clocks below say which reference
  holds. The offsets are ST's `stm32mp25_rcc.h` as
  `mp2_display_state` names them (PLL3 one 0x28 stride below PLL4), the
  field layout ST TF-A's; both are unconfirmed on the board until this runs.
- **Identity**: `bootstate: id model .. rev .. customer .. product .. eco ..
  identity .. date .. time ..`, then one `bootstate: id <name> <hex>` line
  for the feature, minor-feature 0..5 and specs 1..4 words
  (`driver/src/vivante/hw/state_hi.xml.h`, Mesa etnaviv's names).
- **Controls**, after `gc_render_init`: one `bootstate: ctl <name> <hex>`
  line each for `HI_CLOCK_CONTROL`, `HI_IDLE_STATE`, the AXI registers,
  `PM_POWER_CONTROLS`, `PM_MODULE_CONTROLS`, `PM_MODULE_STATUS` and
  `PM_PULSE_EATER`, then `bootstate: ctl fscale <n>/64 dvfs-period <n>
  internal-dfs <0|1>`: what sets how many core clock edges the shader sees.
  The shader's own state (0x0800 up) is loaded through the front end and
  cannot be read back over MMIO; the registers above are all of it that can.

3. **Clock**: `CONFIG_MP2_BOOTSTATE_CLOCK_WAITS` (1000) front-end WAITs of
   0xffff cycles and a fence, against one NOP and a fence. Each is timed with
   CNTPCT, and the probe takes the shortest of three runs. The result is
   `bootstate: gpu-clock <MHz> (...)`. Then the same WAITs once more with
   the GC's own cycle counter (`HI_PROFILE_TOTAL_CYCLES`, 0x078, and
   `HI_PROFILE_IDLE_CYCLES`) read before and after, against CNTPCT:
   `bootstate: gpu-counter <MHz> (...)`, or `n/a` when the counter did not
   move. The counter's reading is not a step: `n/a` does not fail the probe.
4. **Level**: the probe's own GL draws gl_test case 189's check 2 (`half`)
   and check 3 (`mods`) over the whole 64x64 frame, with gl_test.c's shaders
   and `u_x=0.25, u_q=0.125, u_a=0.25, u_b=0.25`. For each it prints one
   line per row with the count of each blue class (exact / x1.3125 / x1.875
   / other, +-1), the counts for the even and odd 2-pixel column pairs, and
   the centre pixel. Then comes the texel pair: a 2x2 RGBA8 texture of
   (128,128,128,128), drawn once as `texture2D(s, uv) * u_colorScale +
   u_colorBias` (scale 1, bias 0, dEQP's TextureRenderer form) and once as
   bare `texture2D`. Blue 128 / 168 / 240 (+-2) is itself a level reading.
   The scaled texel's alpha is read beside it: `bootstate: texel alpha
   scaled 0x<got> want 0x<want> level=<none|excess|short>` (centre pixel;
   `none` within +-2, `excess` above, `short` below). The alpha excess
   changes between boots like the blue level (docs/notes/
   stm32mp257f-dk-lane-z.md section 6.2); it does not enter `level`.
5. **Verdict**:
   `bootstate: verdict level=<none|low|high|other> found=<Hz> set=<Hz>
   clk=<MHz> vgpu=<mV|n/a> pd_before=<on|off|n/a> regs=<hw-init hash>`.
   - `level` is `low` when only exact and x1.3125 blues were seen over the
     four draws, `high` when only exact and x1.875 were seen, `none` when
     every pixel is exact, and `other` otherwise.
   - `vgpu` is the first voltage domain whose name has `gpu`. `n/a` when the
     firmware names none.
   - `pd_before` is the GPU power domain before our power-on.
   - `regs` is the `hw-init` point's hash. The other points' hashes are on
     their `regs <point> hash` lines.

   Then `mp2_bootstate: PASS: readings complete`, or
   `mp2_bootstate: FAIL: <step> <err>` when a step could not run, and the
   layer's end line `mp2: mp2_bootstate done: PSCI SYSTEM_RESET at <n> ms`
   (the runner's `END_RE`). The runner's verdict is `done` with
   `result=pass:mp2_bootstate`.

The level draw (`program`, `draw_full`, `classify`, `level_word`, the
scaled texel program and texture) is `src/lanez_level.c`, which `src/main.c`
includes. The four level programs (`half`, `mods`, `scaled`, `bare`) are
compiled by `level_program` in `src/main.c` with the library's test knob
`gc_debug_set_lane_z_literals(2)` (constant-file literals, no fragment z/w
split) set around each compile and the previous mode restored after it:
the ST row splits fragment mul/mad z and w by default
(docs/notes/stm32mp257f-dk-lane-z.md 6.8), which hides the fault, and a
level read from split programs is `none` on every boot (session
bootstate-session2). `prj.conf` sets `CONFIG_YAKOGL_TEST_KNOBS=y`. An image
built without it prints `bootstate: level cannot be read:
CONFIG_YAKOGL_TEST_KNOBS is off ...` before each draw's compile; read its
frame counts and `level=` lines as `none` by construction, not as a reading.
The frame-count lines remain the level reading; no output line changed.
The DK's dEQP image compiles the same file to print its boot's
level before its first case (`driver/samples/zephyr/deqp`,
`CONFIG_DEQP_MP2_LANE_Z_LEVEL`).

## Reading a log

`verdicts.py` reads one boot's console log back into one line and says
whether it holds:

```
python3 -I tools/probes/stm32mp257f_dk/mp2_bootstate/verdicts.py <run dir>/console.log
mp2_bootstate: boot result=pass level=high found=800000000 set=800000000 clk=800 counter=800 pll3-hse=800000 pll3-hsi=1280000 gpucfgr=0x00000006 model=0x8000 rev=0x6205 customer=0x15 fscale=64 vgpu=n/a pd_before=off regs=........
```

It recomputes the level from the four draws' `frame exact .. low .. high ..
other ..` totals and refuses a verdict line that says another (exit 3), as it
does a `FAIL` line; a log that stops before the verdict or the end line is
exit 1, usage exit 2. `verdicts_selftest.sh` feeds it canned logs (made up in
the shape below, not a measurement); it is the row `tools   mp2_bootstate
verdicts.py on canned consoles (offline)`, declared in that script's own
header (`# gate-row:`, `tools/check_rows.py`). The image row `zephyr
stm32mp257f_dk mp2_bootstate image` is in `../check.rows`.

## Expected lines (shape only)

The values below only show the shape. They are not a measurement. What
boards read from this image, as it was at the time, is in
`docs/notes/stm32mp257f-dk-lane-z.md` section 5 (session
`bootstate-session`).

```
bootstate: firmware state before the power-on
bootstate: scmi > 0544040000000000
bootstate: scmi < 054404000000000000000040
bootstate: fw power-domain 0 state 0x40000000 (off)
bootstate: fw perf version 0x00020000
bootstate: fw perf domain 1 attributes 0x... rate-limit-us ... sustained-khz ... sustained-level ... name ...
bootstate: fw perf domain 1 level[0] ... cost ... latency-us ...
bootstate: fw perf domain 1 limits max ... min ...
bootstate: fw perf domain 1 level 800000000
bootstate: fw voltage domains N
bootstate: fw voltage domain 0 <name> config 0x7 level ... uV
bootstate: fw clocks N
bootstate: fw clock <id> <name> enabled 1 rate ... Hz
bootstate: fw queries N failed 0
bootstate: fw rc 0 have 0x.. err kind 0 step 0 a 0x0 b 0x0
gc_power: ...
bootstate: power-on level found 800000000 set 800000000 (asked 0, 0 = the level found)
bootstate: regs rcc-release 000=00070900 004=7fffffff 008=... 00c=... 014=... 018=...
bootstate: regs rcc-release hash 0x........ shown N changing M
bootstate: regs reset ...
bootstate: regs reset hash 0x........ shown N changing M
mp2_bootstate: build <commit>, 1000 WAITs, lifetime 100000 ms
bootstate: rcc gpucfgr 0x00000006 (reset released, gate on, sleep gate on)
bootstate: rcc muxselcfgr 0x........
bootstate: rcc pll3cfgr 0x........ 0x........ 0x........ 0x........ 0x........ 0x........ 0x........
bootstate: rcc pll3 en 1 rdy 1 frefdiv .. fbdiv .. frac 0x...... dsm . postdiv . . (on) bypass 0
bootstate: rcc pll3-khz hse ... hsi ...
bootstate: id model 0x8000 rev 0x6205 customer 0x.. product 0x.. eco 0x.. identity 0x........ date 0x........ time 0x........
bootstate: id feature 0x........
...
bootstate: regs hw-init ...
bootstate: regs hw-init hash 0x........ shown N changing M
bootstate: ctl clock_control 0x........
...
bootstate: ctl fscale 64/64 dvfs-period . internal-dfs .
bootstate: gpu-clock 800 (MHz; 800.000 MHz from 1000 WAITs x 65535 cycles in ... ticks, empty ... ticks, cntfrq 40000000 Hz)
bootstate: gpu-counter 800 (MHz; 800.000 MHz: total ... cycles, idle ..., in ... ticks)
bootstate: half row 00 30:32 3f:0 5a:32 other:0
...
bootstate: half cols even 30:.. 3f:.. 5a:.. other:..
bootstate: half cols odd 30:.. 3f:.. 5a:.. other:..
bootstate: half pixel (32,32) 0xff5a3050 want 0xff303050; frame exact .. low .. high .. other ..
bootstate: mods row 00 40:.. 54:.. 78:.. other:..
...
bootstate: texel-scaled pixel (32,32) 0x80f08080 want 0x80808080; frame exact .. low .. high .. other ..
bootstate: texel-bare pixel (32,32) 0x80808080 want 0x80808080; frame exact 4096 low 0 high 0 other 0
bootstate: texel pair scaled 0x80f08080 bare 0x80808080 (blue 128 none, 168 low, 240 high)
bootstate: texel alpha scaled 0x80 want 0x80 level=none
bootstate: verdict level=high found=800000000 set=800000000 clk=800 vgpu=n/a pd_before=off regs=........
mp2_bootstate: PASS: readings complete
mp2: mp2_bootstate done: PSCI SYSTEM_RESET at ... ms
```

## The level sweep (`CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP`)

Add `-DCONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP=y` to the build to test, in
one boot, whether the lane-z level follows the GPU's operating point. After
the boot's own `bootstate: verdict` line the probe:

1. reads the levels DESCRIBE_LEVELS lists for performance domain 1
   (`yd_mp2_gpu_levels`, read-only SCMI), up to 16, and adds the level the
   boot's power-on set as the last one: `bootstate: sweep <n> levels, the
   boot's <Hz> last`;
2. for each, calls the driver's re-init entry `gc_reinit`
   (`driver/drivers/gpu/gpu_vivante_gc_rust.c`, only with this option): the
   render service idle (every fence retired), the GPU's interrupt masked,
   the core reset, then the probe's power cycle (`yd_mp2_gpu_power_off`:
   the RCC reset held and the gate off, power domain 0 off; then
   `yd_mp2_gpu_power_on_level` at the level: the level set while the
   supply is off, the domain on, the RCC reset pulsed, idle), then
   `yd_gc_reset`, the interrupt unmasked, `yd_gc_hw_init`, the MMU
   (`gc_mmu_enable`: the page tables in the carveout are kept) and the ring.
   Every SCMI message and OP-TEE frame of the cycle is a `bootstate: sweep
   ...` line;
3. measures the clock again (`bootstate: gpu-clock ...`) and draws case
   189's checks 2 and 3 and the texel pair again with the same programs,
   uniforms and texture. Their lines are `bootstate: sweep-half cols ...`,
   `sweep-half pixel ...` (likewise `sweep-mods`, `sweep-texel-scaled`,
   `sweep-texel-bare`; no row lines), so `verdicts.py` does not take them for
   the boot's draws;
4. prints one line per level, then the end of the sweep:

```
bootstate: sweep level <Hz> found <Hz> set <Hz> clk <MHz|n/a> texel scaled 0x........ bare 0x........ level=<none|low|high|other> alpha=0x<got>/0x<want>/<none|excess|short>
...
bootstate: sweep done <n> levels
```

A failure is `bootstate: sweep FAIL: <step> <err> (...)` instead, and a
failed re-init leaves the GPU unusable; either way the boot's own
`mp2_bootstate: PASS|FAIL` line and the end line follow as without the
option. The level the boot set comes last, so a lane-z level that changes
with the power cycle and not with the level shows as a difference between
the last `sweep level` line and the boot's verdict. Each level costs a few
seconds of console (the SCMI and OP-TEE lines); a list of 16 levels would
need a `CONFIG_YAKOGL_STM32MP2_LIFETIME_S` above 100. No board has run the
sweep yet.

With the option off (the default) the probe, the driver and the crate's
archive build as before: `gc_reinit`, the sweep code and the crate feature
`stm32mp2-bootstate-sweep` (`yd_mp2_gpu_levels`, `yd_mp2_gpu_power_off`)
exist only with it.

## Not here

This image reads one boot's level, and with the sweep the levels of one
boot. With both board options off (`CONFIG_YAKOGL_STM32MP2_BOOTSTATE`,
`CONFIG_YAKOGL_STM32MP2_GPU_LEVEL_KHZ=0`, the defaults), every other DK image
builds as before.
