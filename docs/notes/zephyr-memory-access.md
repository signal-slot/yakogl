<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# How Zephyr images access memory, and one set of memory functions for all

Which CPU pointers of a Zephyr image are Normal memory and which are Device
memory on each board, where `memcpy`, `memmove`, `memset` and `memcmp` come
from, and the design that gives every image with `CONFIG_YAKOGL` the same fast
four and makes the unaligned Rust build the rule (issue #34069).

Sections 1 and 2 describe the tree as it is. Section 3 is a design: nothing in
it is built yet, and each part says which file it changes. The checks behind
section 1 read the source, Zephyr af17c0c8 and built images; no board printed
its SCTLR_EL1. Zephyr paths below start with `zephyr:`.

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

"NC" is `K_MEM_ARM_NORMAL_NC`, "WB" is cached. The Device column lists every
kind of block mapped `K_MEM_CACHE_NONE` and who uses it; the GIC and the
console UART, which Zephyr's own drivers use, are Device on every board.

| Board | Normal: pointer (where it is mapped) and who uses it | Device: block and who uses it |
| --- | --- | --- |
| Armadillo-X2 | Carve-out, NC (`driver/src/vivante/gc_render.c`, `map_carveout`): YakoGL, the Vivante driver. Window and screen buffers inside it: YakoGL, and `memset` and `memcpy` in `board_imx8mp.c`. | GPU, GPC, CCM, LCDIF3, HDMI blocks: drivers archive and `sys_*`. WDOG1, SNVS, CCM_ANALOG: `sys_*`. The M7's TCM (`board_route3.c`, `load_tcm`; the Verdin's route 3, in no X2 image): `sys_write32` only. |
| i.MX 8M Nano | As the Armadillo-X2: carve-out and window, NC. The display sample's framebuffer is WB. | GPU, GPC, CCM, CCM_ANALOG, SRC, display blocks: drivers archive. WDOG1, SNVS: `sys_*`. |
| STM32MP257F-DK | Carve-out and window, NC: YakoGL, the Vivante driver. LTDC framebuffer, NC (`display_yakogl_stm32_ltdc.c`): `memcpy` in `board_stm32mp2.c`. SCMI buffers, WB: drivers archive. | GPU, RCC, SYSCFG, RIFSC, GPIO, LTDC, DSI, I2C: drivers archive. SDMMC1: `sys_*`. |
| AM62P | Carve-out, NC (`driver/src/pvr_fw_boot.c`): YakoGL, the PowerVR driver, `memcpy` and `memset` of the drivers archive. Window, NC (`board_am62p.c`) for the sample and WB (`src/osal/zephyr.c`, `map_phys`) for YakoGL. Display safety layers, WB. | GPU, DSS, DSI, D-PHY: drivers archive and `sys_*`. RTI0, marker UART: `sys_*`. Mailboxes, I2C, GPIO, pin control: Zephyr's drivers. |
| NanoPC-T6 | `mali_mem`, one static block made NC in place (`src/osal/zephyr_mali.c`, `mem_uncache`): the carve-out and the window (YakoGL), firmware sections, rings, tiler heap, page tables (drivers archive). | GPU with its doorbells, CRU, PMU, GRFs, VOP, HDMI and its PHY, WDT0, IOC, GPIO4: drivers archive. The result region, which is DRAM (`t6_result_region.c`): `sys_*`. |
| OK3572-C | `mali_mem` and the window, as on the NanoPC-T6. | GPU with its doorbells, CRU, PMU, GRF, QoS: drivers archive. WDT0: `sys_*`. Two blocks of DRAM: the SCMI shared memory (`ok3572_c_gpu.c`; the drivers archive, aligned words) and the pstore console zone (`ok3572_c_pstore.c`; `sys_*`). |
| Pi 4 (and the reTerminal) | Carve-out, NC (`src/osal/zephyr_v3d.c`): YakoGL, the job builder, the OSAL's `memset` of the tile state. `map_phys` windows, NC: YakoGL. Framebuffer (`rpi_mbox.c`) and static window (`board_rpi4.c`), NC: `memcpy` of `board_show`. Mailbox message, WB. | V3D hub and core, PM, ASB, mailbox, watchdog: `sys_*`. |
| Pi 5 | Carve-out and `map_phys` windows, NC (`src/osal/zephyr_v3d71.c`). Framebuffer, NC (`board_rpi5.c`, `rpi_mbox.c`). Mailbox message, WB. | V3D hub, core and SMS, PM, mailbox, watchdog: `sys_*`. |

Three mappings to keep in mind:

- The Device mappings of DRAM (the result region, the SCMI shared memory, the
  pstore zone) look like memory and are not: never `memcpy` to or from them.
- `rpi_4b_sram.dtsi` disables Zephyr's `/firmware` node. Zephyr's own
  `rpi_fw` and `display_rpi_bcm2711_fb` map shared memory and framebuffer
  `K_MEM_CACHE_NONE` and call `memcpy` on them. Enabling them on the Pi 4
  first needs those mappings made `K_MEM_ARM_NORMAL_NC`.
- The `#else` branches beside `#ifdef K_MEM_ARM_NORMAL_NC` are never compiled
  on arm64: the macro is defined there unconditionally.

### SCTLR_EL1.A per boot route

Zephyr clears the A bit of the level it is entered at (`zephyr:arch/arm64/core/reset.S`).
Entered at EL2 it clears SCTLR_EL2.A; the drop to EL1 (`reset.c`,
`z_arm64_el1_init`) and the MMU enable (`mmu.c`) only set bits in SCTLR_EL1,
so A stays as the previous stage left it. Only the Orange Pi Zero 2W's hook
(`noua.c`, `z_arm64_el1_plat_init`) clears it in our code.

| Board | Route | Entry | Why SCTLR_EL1.A is 0 |
| --- | --- | --- | --- |
| Armadillo-X2 | kexec; U-Boot; direct as BL33 | EL2 | inherited from Linux; from TF-A on the other two |
| i.MX 8M Nano | U-Boot | EL2 | inherited from TF-A |
| STM32MP257F-DK | U-Boot (SD, eMMC, TFTP) | EL2 | inherited from TF-A |
| AM62P | U-Boot (eMMC, netboot); kexec | EL2 | inherited from TF-A; from Linux |
| AM62P | direct, through the stage-2 loader | EL1 | cleared by Zephyr |
| NanoPC-T6 | kexec; U-Boot `go` | EL2 | inherited from Linux; from Rockchip's BL31 |
| OK3572-C | U-Boot `go` | EL2 | inherited from Rockchip's BL31 |
| Pi 4, reTerminal | tryboot | EL2 | **nothing writes it**: the core's reset value, expected 0, guaranteed by no code |
| Pi 5 | tryboot | EL2 | inherited from the firmware's TF-A |

Secondary cores take the same path, with TF-A in the place of the previous
stage.

### Host verdict

"Cleared" is for unaligned Rust and for fast memory functions, with the MMU on.

| Board | Host verdict | Still open |
| --- | --- | --- |
| Armadillo-X2 | cleared | board session |
| AM62P | cleared | board session |
| NanoPC-T6 | cleared | board session |
| Pi 4 (and the reTerminal) | cleared on pointers; SCTLR_EL1.A rests on a reset value | A cleared in our code (section 3.4), board session |
| Pi 5 | cleared | board session |
| OK3572-C | cleared | board check, handed over |
| STM32MP257F-DK | cleared | board check, handed over |
| i.MX 8M Nano | cleared | board check, handed over |

## 2. Where the four functions come from today

The SDK's GCC has two builds of picolibc and picks one by the optimisation
flag of the link: `lib/space/libc.a` with `-Os`, `lib/libc.a` with any other.

| Image | `.config` | Supplier | Loops |
| --- | --- | --- | --- |
| `gl_test` and any image that sets nothing | `SIZE_OPTIMIZATIONS`, Zephyr's default | `lib/space/libc.a`, `mem*-stub.c.o` | one byte at a time, all four |
| `glmark2`, `deqp` | `SPEED_OPTIMIZATIONS` | `lib/libc.a`, `memcpy.S.o` (which is `memmove` too), `memset.S.o`, `memcmp.S.o` | 8 and 16 bytes at a time |
| Orange Pi Zero 2W images, `boot_stage2` | `SPEED_OPTIMIZATIONS`, set in `app.conf` and `prj.conf` | the same as `glmark2` | the same |
| `examples/slint`, `examples/femtovg` | `SIZE_OPTIMIZATIONS` | the application's own Rust archive, for the functions it contains | whole words when source and destination agree in alignment, else a word put together from byte loads |

This holds on all eight boards: nothing in it depends on the board. The first
two rows were read in link maps (`gl_test` of all eight; `glmark2` of the
Armadillo-X2, AM62P, NanoPC-T6, Pi 4 and Pi 5), the last two follow from the
configuration and the link order.

Why it is so:

- **The size build is byte loops by design.** picolibc's C stubs are the
  smallest code, and the SDK builds that variant for size.
- **`glmark2` escapes by accident.** The SDK's `cmake/zephyr/Kconfig` makes
  `SPEED_OPTIMIZATIONS` the default when `CPP_EXCEPTIONS` is set, because its
  `-Os` libstdc++ has no exceptions. An image without C++ exceptions, which is
  what a product is likely to be, gets the byte loops. So `glmark2` cannot show
  what the byte loops cost.
- **A Rust archive can win over the C library.** `compiler_builtins` defines
  the four as weak symbols, and the first archive on the link line that
  defines a symbol supplies it to the whole image. `capi/assemble.cmake` makes
  them local in the YakoGL and the drivers archive. The Slint and FemtoVG
  examples run cargo themselves and link its archive as it is.
- **Strict alignment multiplies the calls.** With `+strict-align` the compiler
  turns many small fixed-size copies into calls of `memcpy`. The two causes
  add up, and the unaligned build removes most of those calls.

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

This was tried in a scratch tree on `gl_test` for the Armadillo-X2: the image
keeps `SIZE_OPTIMIZATIONS`, all four come from the one object, and `-Os` code
elsewhere is unchanged. Both link orders were tried against
`compiler_builtins`.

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
  through `sys_read*`/`sys_write*` or the drivers archive's accessors. Section
  1 found no exception. A "device-safe" copy is not added: it would hide a
  wrong mapping.
- **`DC ZVA` switched off** (HCR_EL2.TDZ or SCTLR_EL1.DZE). DCZID_EL0 then
  reports it as prohibited, and `memset` reads that register and stores
  instead.
- **Interrupt handlers.** `memset` uses `q0`. YakoGL needs `CONFIG_FPU`, and
  with `CONFIG_FPU_SHARING` Zephyr saves the interrupted context at the first
  such access in a handler. `glmark2` images run this way today.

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
  code has no pointer to Device memory: it draws through GL. FemtoVG passes no
  RUSTFLAGS today and gains the variable.
- **`YAKOGL_RUST_LINKAGE=external`:** the application builds the crate and
  chooses its flags. The memory functions are in the module's C part, so it
  gets those.

### 3.6 The unaligned Rust build as the rule

**The default.** `YAKOGL_RUST_UNALIGNED` in `zephyr/Kconfig` becomes
`default y`, preceded by one `default n if` line for the boards that have no
board verdict yet or failed theirs. The line names exceptions and gets shorter
with each board check; when it is empty it goes. It is not a list of boards to
extend: a new board gets the rule, and what the rule asks of it is the mapping
rule of 3.3. A board that breaks that rule stops at the first such access with
a fault that names the address, instead of being slow without a word.

At the start the exceptions are every board without a passed board session:
from the host's side the OK3572-C, the STM32MP257F-DK and the i.MX 8M Nano,
and the two Verdin boards that are not covered by this note (i.MX8MP, iMX95).
The reason for each is the "still open" column of section 1.

**The drivers archive stays strict.** It holds every register pointer, and the
NanoPC-T6's MMU-off entry code is in it and relies on `+strict-align`
(`driver/rust/src/ffi/rk3588.rs`, `nanopc_t6_early.rs`).

**What a stable toolchain gets: a working, strictly aligned archive, and a
warning that says so.** Today `capi/yakogl_capi.cmake` stops when the option is
on and the toolchain is not a nightly. As a default that would make a nightly a
requirement of the library. Instead, when rustc is not a nightly, or has no
`rust-src`, the feature is dropped with one `message(WARNING)` that names the
toolchain, what is missing and what it costs (Rust code that handles unaligned
words byte by byte). The memory functions do not depend on the Rust toolchain,
so a stable build has them in full.

The line `YakoGL: Rust target features '-strict-align'` moves from
`zephyr/CMakeLists.txt` to where the decision is made, so it is printed only
for an archive built that way. `.config` then says what was wanted and this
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

1. **The memory functions.**
   - `zephyr/CMakeLists.txt`: the steps of 3.2.
   - `driver/zephyr/lib/board/orangepi_zero2w/app.conf` and
     `docs/notes/orange-pi-zero-2w-gl.md`: the comments on
     `SPEED_OPTIMIZATIONS`.
   - Section 2 of this note.
   - No Kconfig symbol, nothing in `examples/`.
2. **SCTLR_EL1.A.**
   - `driver/zephyr/lib/board/common/el1_align.h` and `el1_align.c`, new.
   - `driver/zephyr/lib/board/CMakeLists.txt` and `Kconfig`, and the Kconfig
     of each board with its own hook.
   - `nanopc_t6.c`, `ok3572_c.c`, `stm32mp2.c`, `noua.c`.
   - The help text of `YAKOGL_RUST_UNALIGNED`: it says Zephyr runs C code with
     SCTLR_EL1.A clear, which Zephyr ensures only for an entry at EL1.
3. **The unaligned rule**, after the board verdicts and after 2.
   - `zephyr/Kconfig`: the default and its exceptions.
   - `capi/yakogl_capi.cmake`: the stable case and the printed line.
   - `zephyr/CMakeLists.txt`: that line removed.
   - `examples/slint/CMakeLists.txt`, `examples/femtovg/CMakeLists.txt`: the
     flag.
   - The verdicts in section 1 of this note.

How to see that change 1 works in any image: `zephyr.map` names
`libyakogl.a(yakogl_mem.o)` for the four, `nm zephyr.elf` shows each once as
`T`, and `memcpy` and `memmove` share one address.
