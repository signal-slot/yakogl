<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# How Zephyr images access memory, and one set of memory functions for all

Which CPU pointers of a Zephyr image are Normal memory and which are Device
memory on each board, where `memcpy`, `memmove`, `memset` and `memcmp` come
from, and the design that gives every image with `CONFIG_YAKOGL` the same fast
four and makes the unaligned Rust build the rule (issue #34069).

Sections 1 and 2 describe the tree as it is. Section 3 is the design; all four
changes of section 3.8 are built. The checks behind section 1 read the source,
Zephyr af17c0c8 and built images, and its verdicts add the board sessions. No
board has printed its SCTLR_EL1. Zephyr paths below start with `zephyr:`.

## 1. Normal and Device memory, per board

### What decides whether an access may be unaligned

| Mapping flag | Memory type | Unaligned access, `DC ZVA` |
| --- | --- | --- |
| `K_MEM_CACHE_WB`, and the image's own text, data, bss, heap, stacks | Normal, cached | allowed |
| `K_MEM_ARM_NORMAL_NC` | Normal, non-cacheable | allowed |
| `K_MEM_CACHE_NONE` (the same value as `K_MEM_ARM_DEVICE_nGnRnE`) | Device | fault |

(`zephyr:arch/arm64/core/mmu.c`, `__arch_mem_map`.) Two more conditions hold
for the two "allowed" rows:

- SCTLR_EL1.A is 0; with it set, every unaligned access faults.
- The MMU is on. With it off, every data access is an access to Device memory,
  whatever SCTLR_EL1.A says.

### What all eight boards share

- **What YakoGL gets is Normal memory.** Buffers, textures, command streams
  and windows lie in the GPU carve-out or in a `map_phys` view; everything
  else is heap, statics, stacks and the application's arrays.
- **No register pointer reaches the YakoGL archive.** `reg_read` and
  `reg_write` are NULL in the OSAL tables of `zephyr_gc.c`, `zephyr_mali.c`,
  `zephyr_v3d.c` and `zephyr_v3d71.c`. `zephyr.c` (PowerVR) has them, as
  functions that take an offset, and the crate calls neither.
- **Registers are Device memory** and are used one aligned word at a time:
  `sys_read32`/`sys_write32` (and the 8 and 16 bit forms) in C, the volatile
  accessors of the drivers archive in Rust. None is passed to a memory
  function. That archive keeps `+strict-align`.
- **The memory functions run on both Normal types**: `z_gpu_write` and
  `z_gpu_read` of the OSALs, the copy of a window to the screen in the board
  layers, and the drivers' clearing of what they allocate.

### The boards

"NC" is `K_MEM_ARM_NORMAL_NC`, "WB" is cached. The Device column has the
blocks that the code under `driver/` and `src/` maps `K_MEM_CACHE_NONE` for
that board's GL images, and who uses them. Three things are left out of it:

- What Zephyr maps itself: the GIC, its own drivers' blocks and the SoC's
  static region table. The AM62P row names the drivers it uses.
- The probes (`tools/probes/`). They map the register blocks of what they
  probe, and have no YakoGL pointer to them.
- What only another board's image or a build option adds. Those mappings are
  in the list after the table.

| Board | Normal: pointer (where it is mapped) and who uses it | Device: block and who uses it |
| --- | --- | --- |
| Armadillo-X2 | Carve-out, NC (`driver/src/vivante/gc_render.c`, `map_carveout`): YakoGL, the Vivante driver. Window and screen buffers inside it: YakoGL, and `memset` and `memcpy` in `board_imx8mp.c`. | GPU, GPC, CCM; the HDMI chain (TX controller, LCDIF3, PHY, HDMI block control, PVI): drivers archive and `sys_*`. WDOG1, SNVS, and GICD and GICR for the fatal report (`gc_sample.c`): `sys_*`. |
| i.MX 8M Nano | As the Armadillo-X2: carve-out and window, NC. The display sample's framebuffer is WB. | GPU, GPC, CCM, CCM_ANALOG, SRC: drivers archive. WDOG1, SNVS, GICD and GICR, with `YAKOGL_GC_BOARD`: `sys_*`. The display sample (`driver/samples/imx8mn_display800`): CCM, CCM_ANALOG, GPC, DISPLAY_BLK_CTRL, LCDIF, MIPI DSI, I2C2: drivers archive. |
| STM32MP257F-DK | Carve-out and window, NC: YakoGL, the Vivante driver. LTDC framebuffer, NC (`display_yakogl_stm32_ltdc.c`): `memcpy` in `board_stm32mp2.c`. SCMI buffers, WB: drivers archive. | GPU, RCC, SYSCFG, RIFSC, GPIOB, GPIOF, LTDC, DSI, I2C2: drivers archive. USART2 and, with the SD log (`sdlog_mp2.c`), SDMMC1: `sys_*`. |
| AM62P | Carve-out, NC (`driver/src/pvr_fw_boot.c`): YakoGL, the PowerVR driver, `memcpy` and `memset` of the drivers archive. Window, NC (`board_am62p.c`) for the sample and WB (`src/osal/zephyr.c`, `map_phys`) for YakoGL. Display safety layers, WB. | GPU, DSS, DSI with its wrapper, D-PHY: drivers archive and `sys_*`. RTI0, and the console UART for the boot markers (`soc_a53.c`): `sys_*`. Mailboxes, I2C, GPIO, pin control: Zephyr's drivers. |
| NanoPC-T6 | `mali_mem`, one static block made NC in place (`src/osal/zephyr_mali.c`, `mem_uncache`): the carve-out and the window (YakoGL), firmware sections, rings, tiler heap, page tables (drivers archive). | GPU with its doorbells, CRU, PMU, SPI2 (to the PMIC), the GPU's QoS block (`nanopc_t6_mali.c`); VOP and its MMU, HDMI0, the HDPTX0 PHY, SYS_GRF, VOP_GRF, VO1_GRF, HDPTX0_GRF (`board_nanopc_t6.c`); WDT0, IOC, GPIO4 (`nanopc_t6.c`): drivers archive. The result region, which is DRAM (`t6_result_region.c`): `sys_*`. |
| OK3572-C | `mali_mem` and the window, as on the NanoPC-T6. | GPU with its doorbells, CRU, PMU, GRF, QoS: drivers archive. WDT0: `sys_*`. Two blocks of DRAM: the SCMI shared memory (`ok3572_c_gpu.c`; the drivers archive, aligned words) and the pstore console zone (`ok3572_c_pstore.c`; `sys_*`). |
| Pi 4 (and the reTerminal) | Carve-out, NC (`src/osal/zephyr_v3d.c`): YakoGL, the job builder, the OSAL's `memset` of the tile state. `map_phys` windows, NC: YakoGL. Framebuffer (`rpi_mbox.c`) and static window (`board_rpi4.c`), NC: `memcpy` of `board_show`. Mailbox message, WB. | V3D hub and core, PM, ASB, mailbox, watchdog: `sys_*`. |
| Pi 5 | Carve-out and `map_phys` windows, NC (`src/osal/zephyr_v3d71.c`). Framebuffer, NC (`board_rpi5.c`, `rpi_mbox.c`). Mailbox message, WB. | V3D hub, core and SMS, PM, mailbox, watchdog: `sys_*`. |

Device mappings under `driver/` and `src/` that the table leaves out:

| Only in | Mapping | Used by |
| --- | --- | --- |
| A Verdin iMX8MP image, display chain | LCDIF1, DSIM, PWM, MEDIA_BLK_CTRL, GPC, CCM, CCM_ANALOG (`imx8mp_display.c`, `display_yakogl_imx8mp_lcdif.c`, `dsi_yakogl_samsung.c`, `pwm_yakogl_imx.c`, `power_domain_yakogl_imx8mp_media.c`, `gc_panel_console.c`) | drivers archive and `sys_*` |
| The same, route 3 (`YAKOGL_BOARD_IMX8MP_ROUTE3`) | The M7's TCM, CCM and IOMUXC GPR (`board_route3.c`); CCM and CCM_ANALOG (`board_imx8mp_a53_clock.c`) | `sys_*`; the TCM is loaded with `sys_write32` |
| The same, with `..._ROUTE3_A53_RESTART` | IOMUXC GPR and the cluster's MU1 (`board_route3_restart.c`) | `sys_*` |
| The same, with `..._ROUTE3_CLOCK_REPORT` | CCM_ANALOG, CCM and I2C1 (`board_route3_clkdiag.c`) | `sys_*` |
| AM62P with `YAKOGL_SAMPLE_DISPLAY_DUMP` | DSS, DSI, D-PHY (`display_dump.c`) | `sys_read32` |
| AM62P compiled with `PVR_RENDER_TO_FB`, a macro no build file sets | The scan-out framebuffer, which is DRAM (`pvr_selftest.c`) | aligned volatile word loads |
| A Verdin iMX95 image | GPU, display, LVDS, WDOG3, the SCMI shared memory (`verdin_imx95/`); the eMMC controller (`boot_stage2`) | drivers archive and `sys_*` |
| An Orange Pi Zero 2W image | its GPU, clock, display and watchdog pages, the RTC, the log in DRAM (`orangepi_zero2w/`) | drivers archive and `sys_*` |
| A BCM2710 image (Raspberry Pi Zero 2 W) | its two interrupt controllers (`intc_bcm2836_l1.c`, `intc_bcm2835_armctrl.c`) | `sys_*` |

Three mappings to keep in mind:

- Some Device mappings are of DRAM: the NanoPC-T6's result region, the SCMI
  shared memory (OK3572-C, iMX95), the OK3572-C's pstore zone, the Orange Pi
  Zero 2W's log, and the AM62P's framebuffer under `PVR_RENDER_TO_FB`. They
  look like memory and are not: never `memcpy`, `memset` or `memcmp` on them.
- `rpi_4b_sram.dtsi` disables Zephyr's `/firmware` node. Zephyr's own
  `rpi_fw` and `display_rpi_bcm2711_fb` map shared memory and framebuffer
  `K_MEM_CACHE_NONE` and call `memcpy` on them. Enabling them on the Pi 4
  first needs those mappings made `K_MEM_ARM_NORMAL_NC`.
- The `#else` branches beside `#ifdef K_MEM_ARM_NORMAL_NC` are never compiled
  on arm64: the macro is defined there unconditionally.

### SCTLR_EL1.A per boot route

Our own code clears it on every arm64 board, on every core, before the MMU is
on: `board_el1_allow_unaligned` (`driver/zephyr/lib/board/common/el1_align.h`),
called from `z_arm64_el1_plat_init`, the hook at the end of Zephyr's EL1 setup.
A board with a hook of its own calls it there; `common/el1_align.c` is the hook
of all others.

Zephyr alone does not ensure it. It clears the A bit of the level it is entered
at (`zephyr:arch/arm64/core/reset.S`). Entered at EL2 it clears SCTLR_EL2.A; the
drop to EL1 (`reset.c`, `z_arm64_el1_init`) and the MMU enable (`mmu.c`) only
set bits in SCTLR_EL1, so without the hook A would stay as the previous stage
left it:

| Board | Route | Entry | SCTLR_EL1.A before our hook |
| --- | --- | --- | --- |
| Armadillo-X2 | kexec; U-Boot; direct as BL33 | EL2 | as Linux left it; as TF-A left it on the other two |
| i.MX 8M Nano | U-Boot | EL2 | as TF-A left it |
| STM32MP257F-DK | U-Boot (SD, eMMC, TFTP) | EL2 | as TF-A left it |
| AM62P | U-Boot (eMMC, netboot); kexec | EL2 | as TF-A left it; as Linux left it |
| AM62P | direct, through the stage-2 loader | EL1 | cleared by Zephyr |
| NanoPC-T6 | kexec; U-Boot `go` | EL2 | as Linux left it; as Rockchip's BL31 left it |
| OK3572-C | U-Boot `go` | EL2 | as Rockchip's BL31 left it |
| Pi 4, reTerminal | tryboot | EL2 | the core's reset value: nothing before the hook writes it |
| Pi 5 | tryboot | EL2 | as the firmware's TF-A left it |

Secondary cores take the same path and run the same hook, with TF-A in the
place of the previous stage.

### Verdict

From the host's side all eight boards are cleared for both parts: no pointer to
Device memory reaches the library or the memory functions, and SCTLR_EL1.A is
clear. "Cleared" holds with the MMU on. The memory functions have one more
condition than the unaligned Rust code: they use SIMD registers, so an image
that calls them in an interrupt handler needs `CONFIG_FPU_SHARING=y` (section
3.3). The images of all eight boards have it.

The memory functions are in every image. The unaligned Rust build
(`CONFIG_YAKOGL_RUST_UNALIGNED`, section 3.6) is the default except on the
boards marked "off", which are the exceptions in `zephyr/Kconfig`:

| Board | Unaligned Rust by default | Reason |
| --- | --- | --- |
| Armadillo-X2 | on | board session passed, a small gain: the GL calls take less CPU time, the swap, most of a frame's, does not change |
| Pi 5 | on | board session passed, shorter frames where the CPU copies a depth texture |
| Orange Pi Zero 2W | on | brought up with it (`orange-pi-zero-2w-gl.md`) |
| Pi 4 (and the reTerminal) | off | no gain: the board session, on the reTerminal, ran without a fault, and the CPU time per frame did not change |
| NanoPC-T6 | on | board session passed: the CPU takes less time in some glmark2 scenes, no fault, and no picture changed |
| AM62P | on | board session passed: the CPU takes a little less time in some glmark2 scenes and a little more in one, no fault, and no picture changed |
| OK3572-C | off | cleared on the host only; board check open |
| STM32MP257F-DK | off | cleared on the host only; board check open |
| i.MX 8M Nano | off | cleared on the host only; board check open |
| Verdin iMX8MP | off | board not available, so no session. It has the Armadillo-X2's SoC, but a display chain and boot routes of its own (the second table above). |
| Verdin iMX95 | off | board not available, so no session; its pointers were not checked for this note |

The sessions are the slices `tools/cts/log/2026-12-30-{x2,pi5,reterminal,t6,am62p}-*-cpuarms`.

## 2. Where the four functions come from

In every arm64 image with `CONFIG_YAKOGL` and the toolchain's picolibc, from one
object: `yakogl_mem.o`, a member of `libyakogl.a`. `zephyr/CMakeLists.txt` takes
it out of the C library's speed build at configure time (section 3.2). It moves
8 and 16 bytes at a time, and `memcpy` is `memmove` too.

Neither the board nor the optimisation level nor another Rust archive changes
that. What would supply the four without the object:

| Image | `.config` | Supplier without `yakogl_mem.o` | Its loops |
| --- | --- | --- | --- |
| `gl_test` and any image that sets nothing | `SIZE_OPTIMIZATIONS`, Zephyr's default | `lib/space/libc.a`, `mem*-stub.c.o` | one byte at a time, all four |
| `glmark2`, `deqp` | `SPEED_OPTIMIZATIONS` | `lib/libc.a`, `memcpy.S.o` (which is `memmove` too), `memset.S.o`, `memcmp.S.o` | the same code as `yakogl_mem.o` |
| Orange Pi Zero 2W images | `SPEED_OPTIMIZATIONS`, set in `app.conf` | the same as `glmark2` | the same code |
| `examples/slint`, `examples/femtovg` | `SIZE_OPTIMIZATIONS` | the application's own Rust archive, for the functions it contains | whole words when source and destination agree in alignment, else a word put together from byte loads |

So `glmark2`, `deqp` and the Orange Pi Zero 2W images gain nothing from the
object, and a `glmark2` run cannot show what the byte loops cost.

Why the suppliers differ:

- **The SDK's GCC has two builds of picolibc** and picks one by the optimisation
  flag of the link: `lib/space/libc.a` with `-Os`, `lib/libc.a` with any other.
- **The size build is byte loops by design.** picolibc's C stubs are the
  smallest code, and the SDK builds that variant for size.
- **`glmark2` is built for speed by accident.** The SDK's
  `cmake/zephyr/Kconfig` makes `SPEED_OPTIMIZATIONS` the default when
  `CPP_EXCEPTIONS` is set, because its `-Os` libstdc++ has no exceptions. An
  image without C++ exceptions, which is what a product is likely to be, is
  built for size.
- **A Rust archive can win over the C library.** `compiler_builtins` defines
  the four as weak symbols, and the first archive on the link line that
  defines a symbol supplies it to the whole image. `capi/assemble.cmake` makes
  them local in the YakoGL and the drivers archive. The Slint and FemtoVG
  examples run cargo themselves and link its archive as it is; its weak copies
  lose to the strong ones of `yakogl_mem.o`.
- **Strict alignment multiplies the calls.** With `+strict-align` the compiler
  turns many small fixed-size copies into calls of `memcpy`. The two causes
  add up, and the unaligned build removes most of those calls.

Outside the rule: an image without `CONFIG_YAKOGL` (`boot_stage2` sets
`SPEED_OPTIMIZATIONS` itself) and an image with another C library.

Not affected: Zephyr clears the BSS with `arch_early_memset`, a function of its
own (`zephyr:arch/arm64/core/early_mem_funcs.S`).

## 3. The design

### 3.1 The choice

| | `SPEED_OPTIMIZATIONS` in every image | The four from the SDK's speed build | Our own functions |
| --- | --- | --- | --- |
| What changes | every C file's code, size and timing, and the whole C library | the four functions | the four functions |
| Rule for every image? | No. The choice is the application's: a module can add a default, but the first default Kconfig reads wins and an application's `prj.conf` overrides it. | Yes, the module links them | Yes, the module links them |
| Against a foreign Rust archive | No. `lib/libc.a` comes after it on the link line, so the weak copies still win. | Yes (3.2) | Yes (3.2) |
| Code to own | none | none | assembly with a licence entry, tests and a reason to differ from Arm's routines, which the SDK already ships |

**Chosen: the four functions from the SDK's speed build, linked by the YakoGL
module into every image with `CONFIG_YAKOGL`.** It has no option, so there is
nothing for a new image to forget. The optimisation level stays the
application's choice and no longer decides how fast memory is copied.

### 3.2 How they are linked

In `zephyr/CMakeLists.txt`, for `CONFIG_ARM64` with
`CONFIG_PICOLIBC_USE_TOOLCHAIN`:

1. Ask the compiler for the archive: `${CMAKE_C_COMPILER} -O2
   -print-file-name=libc.a`. No path of the SDK is written down.
2. Take the functions out by symbol, not by member name:
   `${CMAKE_LINKER} -r -u memcpy -u memmove -u memset -u memcmp -o
   yakogl_mem.o <libc.a>`.
3. Stop the configure if the object does not define exactly these four or
   leaves a symbol undefined: another SDK may split its files differently.
4. Add the object to the `yakogl` library with `target_sources`.

`yakogl` is a Zephyr library, so it is linked whole and the four are strong
definitions that are always present. Everything else follows from the linker's
rules:

- The C library's members are not pulled in, because the symbols are defined.
- A weak definition of a Rust archive loses to a strong one, whichever comes
  first on the link line.
- Another strong definition is a link error that names both, not a silent
  choice.

An arm64 image with another C library (picolibc as a module, another
toolchain) keeps that library's functions, and the configure says so. No image
of this repository is built that way.

Images without `CONFIG_YAKOGL` are outside the rule. The one that moves much
memory, `boot_stage2`, sets `SPEED_OPTIMIZATIONS` itself; it has no other
archive that could win.

### 3.3 How the functions treat each kind of memory

- **Normal, cached.** The case they are written for.
- **Normal, non-cacheable.** The same code; there is no second set. Unaligned
  accesses are allowed, and so is `DC ZVA`, which `memset` uses for larger
  zero fills. Wider accesses matter more here, since each one is a bus access.
  None of the four touches a byte outside the range it is given, so a
  neighbouring buffer the GPU writes is safe.
- **Device.** Not supported, as for any C library. The rule is on the mapping:
  memory that code copies to or from is mapped `K_MEM_ARM_NORMAL_NC` or cached,
  never `K_MEM_CACHE_NONE`; what is mapped `K_MEM_CACHE_NONE` is reached only
  through `sys_read*`/`sys_write*`, the drivers archive's accessors or, in the
  `PVR_RENDER_TO_FB` build, aligned volatile loads. Section 1 found no
  exception. A "device-safe" copy is not added: it would hide a
  wrong mapping.
- **`DC ZVA` switched off** (HCR_EL2.TDZ or SCTLR_EL1.DZE). DCZID_EL0 then
  reports it as prohibited, and `memset` reads that register and stores
  instead.

**SIMD registers, interrupt handlers and `CONFIG_FPU_SHARING`.** `memset` uses
`q0` and `memcmp` uses `q0` to `q5`; `memcpy` and `memmove` use general
registers only. The byte loops of the size build use no SIMD register. What a
call in a handler does to the interrupted thread depends on the option:

| `CONFIG_FPU_SHARING` | What Zephyr does | A `memset` or `memcmp` in a handler |
| --- | --- | --- |
| `y` | Every exception entry closes the FP/SIMD registers (`zephyr:arch/arm64/core/fpu.c`, `z_arm64_fpu_enter_exc`). The first use in a handler traps, and the trap saves the owning thread's registers before it opens them. | safe; the first use costs one trap and one save, and the rest of that handler runs with interrupts masked |
| `n` | The registers are open from the start (`reset.c`) and nothing saves them: `fpu.c` is not built, and the exception entry and the thread switch have no code for them. | overwrites the interrupted thread's `q0` (or `q0` to `q5`) without a word |

**So the design requires `CONFIG_FPU_SHARING=y`, and the configure enforces
it.** The warning in `zephyr/CMakeLists.txt` for `CONFIG_YAKOGL` without
`CONFIG_FPU_SHARING` becomes a `FATAL_ERROR`, like the check of `CONFIG_FPU`
above it. Zephyr allows `n` only for an image whose code uses no FP
instruction outside one thread (`zephyr:arch/Kconfig`, `FPU_SHARING`). An
image that takes its `memset` from this module cannot promise that, however
few of its threads call GL.

**The STM32MP257F-DK changes to `=y`.** Three files set `n`: the board layer's
`stm32mp2/app.conf`, which reaches `gl_test`, `glmark2`, `deqp` and the
examples, and the `prj.conf` of the probes `mp2_bootstate` and
`mp2_gpu_scanout`. The setting is a fault today, before any change of the
memory functions:

- The DK's `glmark2` image is built for speed and already has the SIMD
  `memset` and `memcmp`.
- The Rust code uses SIMD registers anywhere, and a thread switch does not
  save them. On the Armadillo-X2, with the same Vivante code, `gl_test`'s
  `texture` and `ctx2` failed for this reason with `n` and pass with `y`
  (`tools/cts/log/2026-12-19-x2-gltest-e630b07b/`).

The comment in `app.conf` gives a reason for `n`: with sharing on, `printk`
from an interrupt handler stores argument registers through the FPU, which is
disabled there. The access does trap, and Zephyr handles the trap:

- **`printk` in a handler.** `z_arm64_fpu_trap` recognises the
  `str q<n>, [sp, #imm]` instructions of a variadic function's entry, stores
  zeros in their place and goes on (`simulate_str_q_insn`). Any other SIMD
  instruction gets the save described above.
- **A fatal error**, in a thread or in a handler. The report runs one
  exception level deeper and its SIMD accesses take the same trap, so the
  register dump and `k_sys_fatal_error_handler` may call `printk`, `memset`
  and `memcmp`. Each nested trap needs one more exception frame on the stack
  in use.
- **A stack overflow** found by `CONFIG_ARM64_STACK_PROTECTION` has no stack to
  spare for that. `zephyr:arch/arm64/core/fatal.c` saves the registers and
  opens them before it prints.

Considered for the DK and not taken:

- Keeping the byte loops there: the thread switch and the DK's `glmark2` stay
  broken, and one board has other memory functions than the rest.
- A second set without SIMD: code to own, and the Rust code still uses the
  registers.

### 3.4 Before the MMU is on

There, neither an unaligned access nor `DC ZVA` is allowed, and the four must
not be called.

- **Zephyr's start** uses `arch_early_memset` and `arch_early_memcpy`. They
  have names of their own, so the new definitions do not replace them. They
  must never be routed to the four.
- **Our entry hooks** call none of the four. `check_early_hooks.cmake` of the
  NanoPC-T6 walks the linked image and refuses a call to `memset`, `memcpy` or
  `memmove`; the OK3572-C's refuses a call out of its hook. Both look for the
  usual names, which is one more reason to keep them: the design introduces no
  new function name.
- **The i.MX8M's `soc_prep_hook`** (Armadillo-X2, i.MX 8M Nano) is the one
  place with a `memset` in its source: 8 bytes, in the HAL's
  `RDC_GetDefaultPeriphAccessConfig`. GCC makes it one aligned store at `-Os`
  and at `-O2`, so no call is made. The source does not guarantee that. If a
  compiler ever emitted the call, the byte loop would survive it and the fast
  `memset` could fault on a 4-byte aligned address. `glmark2` images are in
  that position today; the design puts the `-Os` images there too. So a change
  of the SDK, or of these functions, includes reading that function's
  disassembly.
- **SCTLR_EL1.A** is cleared by our code instead of inherited: an inline
  helper, `driver/zephyr/lib/board/common/el1_align.h`, writes SCTLR_EL1 with A
  cleared. The hooks that exist call it (`nanopc_t6.c`, `ok3572_c.c`,
  `stm32mp2.c`, and `noua.c` in place of its own line). For the other boards
  `common/el1_align.c` defines `z_arm64_el1_plat_init` with it. A Kconfig
  symbol without a prompt, selected by each board that has its own hook, keeps
  the two definitions apart. The hook runs on every core. This is a condition
  of 3.6, and it is what turns the Pi 4's verdict from expected into
  guaranteed.

### 3.5 Other Rust archives: Slint and FemtoVG

- **Memory functions:** nothing to do in `examples/slint` or
  `examples/femtovg`. Their archives' weak copies lose to the module's strong
  ones, and so do those of an application outside this repository. Passing
  such an archive through `capi/assemble.cmake` would also work, but each
  application would have to remember it.
- **Unaligned words:** `CONFIG_YAKOGL_RUST_UNALIGNED` reaches the YakoGL
  archive only. Both examples already build `core` and `alloc` with
  `-Z build-std` on a nightly, so with the option on their `CMakeLists.txt`
  adds `-Zllvm-target-feature=-strict-align` to the RUSTFLAGS they pass. Their
  code has no pointer to Device memory: it draws through GL.
- **`YAKOGL_RUST_LINKAGE=external`:** the application builds the crate and
  chooses its flags. The memory functions are in the module's C part, so it
  gets those.

### 3.6 The unaligned Rust build as the rule

**The default.** `YAKOGL_RUST_UNALIGNED` in `zephyr/Kconfig` is
`default y`, preceded by one `default n if` line for the boards that have no
board verdict yet, failed theirs or gained nothing. The line names exceptions and gets shorter
with each board check; when it is empty it goes. It is not a list of boards to
extend: a new board gets the rule, and what the rule asks of it is the mapping
rule of 3.3. A board that breaks that rule stops at the first such access with
a fault that names the address, instead of being slow without a word.

The exceptions and the reason for each are the "off" rows of section 1's
verdict table.

**The drivers archive stays strict.** It holds every register pointer, and the
NanoPC-T6's MMU-off entry code is in it and relies on `+strict-align`
(`driver/rust/src/ffi/rk3588.rs`, `nanopc_t6_early.rs`).

**What a stable toolchain gets: a working, strictly aligned archive, and a
warning that says so.** Stopping there would make a nightly a requirement of the
library. Instead, when rustc is not a nightly, or has no `rust-src`,
`capi/yakogl_capi.cmake` drops the feature with one `message(WARNING)` that names the
toolchain, what is missing and what it costs (Rust code that handles unaligned
words byte by byte). The memory functions do not depend on the Rust toolchain,
so a stable build has them in full.

The line `YakoGL: Rust target features '-strict-align'` is printed where the
decision is made, so only for an archive built that way. `.config` then says what was wanted and this
line what was built; a board session that compares the two builds reads the
line. The board runners build with a nightly already.

Considered for stable and not taken:

- `-C target-feature=-strict-align`: a stable rustc accepts it with a warning
  today, and it is announced as a future hard error (rust-lang/rust issue
  162235). It would also leave the precompiled `core` strict.
- `RUSTC_BOOTSTRAP=1`: it opens unstable features on a compiler whose users
  chose stable to avoid them.
- Another target without `+strict-align`, such as `aarch64-unknown-linux-musl`:
  its code generation assumes an operating system (thread-local storage,
  position-independent code).

### 3.7 What is reused from the Orange Pi Zero 2W

Pull request #34928 solved both causes for one board, and its commits for this
are on main (`docs/notes/orange-pi-zero-2w-gl.md`, "How the Rust code is
built").

| Its part | Here |
| --- | --- |
| `YAKOGL_RUST_UNALIGNED` and the `LLVM_FEATURE` path of `yakogl_capi.cmake` | reused; the board's `default y if` line is absorbed by the general default |
| Clearing SCTLR_EL1.A in `noua.c` | reused as the shared helper |
| `capi/assemble.cmake` making the archive's own copies local | unchanged, still needed: the archives also carry libm names |
| `CONFIG_SPEED_OPTIMIZATIONS=y` in the board's `app.conf`, for the memory functions | not copied to other boards. On this one the reason in its comment is gone with 3.2; what is left is the optimisation of the C code. |

### 3.8 The files, one change per pull request

1. **FPU sharing on the STM32MP257F-DK**, before 2, whose configure check would
   otherwise stop every DK image with YakoGL.
   - `driver/zephyr/lib/board/stm32mp2/app.conf`,
     `tools/probes/stm32mp257f_dk/mp2_bootstate/prj.conf` and
     `tools/probes/stm32mp257f_dk/mp2_gpu_scanout/prj.conf`:
     `CONFIG_FPU_SHARING=y`, and the comments that give the old reason.
   - The DK's rows in section 1 of this note.
   - It corrects a fault by itself, so it does not wait for the others. Its
     board check goes with the DK's other one.
2. **The memory functions.**
   - `zephyr/CMakeLists.txt`: the steps of 3.2, and the `FATAL_ERROR` of 3.3
     in place of the warning.
   - `zephyr/Kconfig`: the FPU paragraph of `YAKOGL`'s help, which asks for
     `CONFIG_FPU_SHARING` only once a second thread uses the FPU.
   - `driver/zephyr/lib/board/orangepi_zero2w/app.conf` and
     `docs/notes/orange-pi-zero-2w-gl.md`: the comments on
     `SPEED_OPTIMIZATIONS`.
   - Section 2 of this note.
   - No new Kconfig symbol, nothing in `examples/`.
3. **SCTLR_EL1.A.**
   - `driver/zephyr/lib/board/common/el1_align.h` and `el1_align.c`, new.
   - `driver/zephyr/lib/board/CMakeLists.txt` and `Kconfig`, and the Kconfig
     of each board with its own hook.
   - `nanopc_t6.c`, `ok3572_c.c`, `stm32mp2.c`, `noua.c`.
   - The help text of `YAKOGL_RUST_UNALIGNED`: it says Zephyr runs C code with
     SCTLR_EL1.A clear, which Zephyr ensures only for an entry at EL1.
4. **The unaligned rule**, after the board verdicts and after 3.
   - `zephyr/Kconfig`: the default and its exceptions.
   - `capi/yakogl_capi.cmake`: the stable case and the printed line.
   - `zephyr/CMakeLists.txt`: that line removed.
   - `examples/slint/CMakeLists.txt`, `examples/femtovg/CMakeLists.txt`: the
     flag.
   - The verdicts in section 1 of this note.

How to see that change 2 works in any image: `zephyr.map` names
`libyakogl.a(yakogl_mem.o)` for the four, `nm zephyr.elf` shows each once as
`T`, and `memcpy` and `memmove` share one address.
