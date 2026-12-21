<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-21-x2-gltest-7cf13d17-linuxcmp

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
The question: are the shader rates gl_test case 262 `vsfscost` measured
(`2026-12-21-x2-gltest-9a0f677b-vsfscost`: half a cycle per vertex-shader
instruction and vertex, two cycles per fragment-shader instruction and 2x2
quad, if the core runs at 800 MHz) the hardware's, or is something in our
set-up off? Answered by running the same work under the board's own Linux
and its vendor GPU driver, and our image at Linux's clock.

## What ran, against what

- Base: main `7cf13d17` (7cf13d1738555a259e24b54d243a5464385bcb88), case
  262 as committed (driver/tools/pvrlab/gl_test_vsfscost.inc, 72 arms).
- Images (`IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh <name> 262`,
  the sweep configuration, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`), Zephyr
  v4.4.0 af17c0c8aa2a:
  - B800, the default (`# CONFIG_YAKOGL_DRV_GPU_VIVANTE_1000MHZ is not
    set`: GPU3D core and shader roots on SYSTEM_PLL1, 800 MHz):
    sha256 `bd1dfc6256e6e71b9c564357bbb03519f308d4baa085991a744c5aa4b1f455f7`,
    GC_BUILD_STAMP 2026-12-21T18:00:44Z
  - C1000, the same with `-DCONFIG_YAKOGL_DRV_GPU_VIVANTE_1000MHZ=y` (core
    and shader roots on SYSTEM_PLL2, 1000 MHz; AXI 800 and AHB 400 MHz
    as in B800): sha256
    `8237122c4f5ef7cc21fc2987a07694b079b3249f362c0ef60467b7b96ec709d3`
- Run, each: `SEL=0 X2_KEEP_KEY=1 tools/board.sh x2 run <image> <logdir>
  <name>` (kexec-dev, a development run; BOARD_HOST from the environment,
  BOARD_UART not set). The console (UART2) was read through the farm's
  console lease, read only; `b-ours-800.console.txt` and
  `c-ours-1000.console.txt` keep the image's GPU bring-up lines and case
  262's lines.
- Linux: the board's own Armadillo Base OS (kernel 6.12.105-0-at). Its GPU
  driver is NXP's vendor stack: galcore 6.4.11.p4.1190909 built into the
  kernel (`/dev/galcore`, a `vivante` DRM render node), the userspace
  (libEGL, libGLESv2, libgbm, libVSC: "OpenGL ES 3.1
  V6.4.11.p4.1190909", GL_RENDERER "Vivante GC7000UL") under
  /opt/firmware, used by the board's at-debian-image container. No Mesa,
  no etnaviv kernel driver. Nothing was installed or changed on the board:
  `tools/vivante/linux_vsfscost.c` (case 262's shaders, geometry, target
  and arms, plus three arms whose fragment chain starts from
  gl_FragCoord) was cross-built on the host against the board's own
  headers and libraries, copied to /tmp and run in the existing container
  image (`podman run --rm --device /dev/dri --device /dev/galcore -v
  /opt/firmware:/opt/firmware:ro`, LD_LIBRARY_PATH to the vendor
  libraries). EGL on GBM over the render node, surfaceless context, ES 3.0
  context, 512x512 RGBA8 texture FBO. No container ran besides it.
  GL_EXT_disjoint_timer_query is absent, so every Linux time is CPU wall
  time around glFinish: `batch` is 8 draws between two glFinish calls,
  divided by 8 (the GPU's throughput; the submit overlaps the GPU), the
  number compared below; `finish1` is one draw between two glFinish calls
  (submit and wait included). Each is the minimum of 3 repetitions after a
  warm-up draw.
  - run 1 (`d-linux-run1.txt`): before the two image runs, from the
    source before its arm-prefix argument (the same arms and timing);
  - run 2 (`e-linux-run2.txt`): after them, from the source as committed.
- Order (board clock, UTC): Linux run 1, B800 (18:10:13 to 18:10:54),
  C1000 (from 18:12), Linux run 2. Both image runs ended with the
  image's own reset and came back on ssh by themselves.

## Verdict lines (verbatim)

- B800: `board.sh x2 vfc800 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0106ff01,00000000 back_after=33s (kexec-dev: a development run, never a row)`
- C1000: `board.sh x2 vfc1000 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,0106ff01,00000000 back_after=31s (kexec-dev: a development run, never a row)`
- Linux: both runs ended `vsfscost-linux: done (0 failed)`, every arm
  `error 0x0`.

Both images printed `gl_test: case 262 vsfscost: PASS` and
`I: gc_gl_test: PASS`.

## Clocks

- Ours (driver/rust/src/gpu/vivante/power.rs `ROOTS`): GPU3D_CORE and
  GPU3D_SHADER roots mux 2 (SYSTEM_PLL1, 800 MHz) /1, GPU_AXI mux 1
  (SYSTEM_PLL1) /1 = 800 MHz, GPU_AHB mux 1 /2 = 400 MHz. Measured: the
  HI busy cycles over the GPU busy time (CPU timer) of each arm are 800 MHz
  in B800 (T K20 wide2: 21874524 cycles in 27359 us) and 1000 MHz in
  C1000 (21874613 cycles in 21893 us). The bring-up line still says
  `core clock 800000000 Hz` in C1000: it prints the devicetree's
  `clock-frequency` (driver/drivers/gpu/gpu_vivante_gc_rust.c
  `GC_CLOCK_HZ`), which the Kconfig option does not change; that value
  also sets the idle loop's WAIT length, nothing timed here.
- Linux (the board's devicetree, `f-linux-clocks.txt`): core and shader
  `assigned-clock-rates` 1000000000 with parent clock 65
  (IMX8MP_SYS_PLL2_1000M), AXI 800000000 and AHB 400000000 with parent 56
  (IMX8MP_SYS_PLL1_800M). galcore's own measurement: gpu0 mc and sh clock
  1000 MHz. VDD_SOC (PCA9450 BUCK1) is 0.95 V: the SoC's overdrive
  voltage, which the 1000 MHz rate needs (IMX8MPRM Table 5-1). The CCM
  itself could not be read under Linux (CONFIG_IO_STRICT_DEVMEM, the clock
  driver holds the range; no debugfs).
- So Linux runs the GC7000UL's core and shader 25 % faster than our default
  (1000 against 800 MHz); AXI and AHB are the same.

## Result

GPU time of one draw (8192 quads, 512x512), us. Ours: case 262's busy
minimum. Linux: run 2's `batch` (run 1 within 3 % on every arm over 2.5 ms;
up to 8 % on the arms under 2 ms). Ratio: Linux over ours at the same clock (C1000).

| arm | ours 800 | ours 1000 | Linux 1000 | Linux / ours 1000 |
|---|---:|---:|---:|---:|
| T r0 k0 zero | 196 | 155 | 147 | 0.95 |
| T r0 k0 wide2 | 361 | 291 | 285 | 0.98 |
| T r0 k20 thin0 | 208 | 166 | 146 | 0.88 |
| T r0 k10 wide2 | 13835 | 11069 | 11045 | 1.00 |
| T r0 k20 thin1 | 18295 | 14636 | 14626 | 1.00 |
| T r0 k20 wide2 | 27359 | 21893 | 21875 | 1.00 |
| T r0 k20 big | 18677 | 14945 | 14980 | 1.00 |
| C10 r0 k0 zero | 2447 | 1956 | 2064 | 1.06 |
| C20 r0 k0 zero | 4698 | 3758 | 3840 | 1.02 |
| C40 r0 k0 zero | 9212 | 7369 | 7513 | 1.02 |
| C40 r0 k20 wide2 | 36419 | 29294 | 29179 | 1.00 |
| L r0 k0 zero | 8382 | 6708 | 1748 | 0.26 |
| L r0 k0 wide2 | 8528 | 6832 | 1726 | 0.25 |
| L r0 k10 wide2 | 22041 | 17625 | 12579 | 0.71 |
| L r0 k20 wide2 | 35597 | 28478 | 23334 | 0.82 |
| L r0 k20 thin1 | 26505 | 21209 | 16030 | 0.76 |
| T r1 k0 zero | 271 | 217 | 275 | 1.27 |
| T r3 k0 zero | 721 | 570 | 406 | 0.71 |
| T r7 k0 zero | 2124 | 1698 | 882 | 0.52 |
| T r7 k10 wide2 | 15166 | 12131 | 12117 | 1.00 |
| C40 r7 k0 zero | 20857 | 17094 | 8527 | 0.50 |
| L r7 k0 zero | 21030 | 17297 | 3777 | 0.22 |
| L r7 k10 wide2 | 27171 | 22166 | 13584 | 0.61 |

Every arm of both runs is in the three run files.

- The fragment stage: the same rate. Every fragment-bound arm (T K3, K10,
  K20 in thin1, wide2 and big; C10/C20/C40 with K10, K20) costs the same
  under Linux as under our image at 1000 MHz, within 1 %. In cycles both
  give 445 a 2x2 quad for T K20 wide2 (49152 quads); Mesa etnaviv
  26.2.1 (`etna_shc`) and our compiler give that fragment shader 221
  instructions. The three gl_FragCoord arms (`k<K>f`) cost what the
  uniform-only chains cost (T K20 wide2 22128 against 21875 us): the vendor
  compiler does not take the chain out of the shader, so the comparison
  is like for like.
- The vertex stage with ALU chains: the same rate. C10, C20, C40 without
  varyings take 1 to 6 % longer under Linux than ours at 1000 MHz; our
  compiler and Mesa's give them 119/229/449 and 118/229/448 instructions.
- B800 against C1000: every arm's HI cycle count is the same (T K20 wide2
  21874524 / 21874613, L r0 zero 6703452 / 6705978, C40 K20 wide2
  29130502 / 29289517): the time scales with the clock alone (0.80).
- The line stand-in L: Linux needs about a quarter of our vertex time
  (1748 against 6708 us at the same clock; 1.7 M against 6.7 M cycles).
  The rate per instruction is the same as the chains', so the vendor
  compiler's code for this shape is about a quarter as long, about 100
  instructions against our 409 (an inference from the cycles; the vendor
  compiler's output was not read: its VC_OPTION/VSC_OPTION dump printed
  nothing in this build). Our 409 instructions (host count, the online
  compiler on main) are mostly integer division and modulo by constants
  lowered in full (by 256, -256, 3 and the uint 256 ones of the shape): 56
  `imullo0`, 60 `rshift`, 37 `and`, 33 `select`, 30 `cmp`, 10 `iabs`, 19
  `i2f`, 8 `f2i`, 8 `load`, 95 `add`, 27 `mov`. Mesa's `etna_shc` does not
  compile the shape (an assertion in its liveness pass), so there is no
  Mesa count for it.
- Varyings: on main (Mesa's VS_HALTI5_UNK008A0, C = 0x110 / count) the
  vertex stage with 3 and 7 varyings is up to twice as slow as Linux at the
  same clock (T r7 zero 1698 against 882 us, C40 r7 zero 17094 against
  8527). The change measured in `2026-12-21-x2-gltest-9a0f677b-vsfscost`
  (C = 0x44 / count, image I) gave T r7 zero 779 us and C40 r7 zero 10091
  us at 800 MHz, that is 623 and 8073 us at 1000 MHz: as fast as Linux or
  faster. That change is not in `7cf13d17`.
- VS_LOAD_BALANCING: Mesa's formula with the GC7000UL's hwdb row (model
  0x7000 rev 0x6204 product 0x70003 customer 0x11: 2 shader cores, vertex
  output buffer 1024, vertex cache 16) gives 0x0f3f0241 for one output and
  0x0f3f0311 for eight (`etna_shc`); src/shaderc/online/abi.rs computes the
  same formula with the same three constants. Our image reads the same part
  (the console's identity and "2 shader cores, 1 pixel pipe(s)"). The
  vendor driver's state words could not be read on this board (no
  debugfs, its command stream is not exposed), so the comparison of words
  is with Mesa only.

## Verdict

The measured rates are the hardware's: per GPU cycle, the GC7000UL runs
the fragment chains and the vertex ALU chains at the same rate under the
vendor driver as under ours. What differs:

1. The clock: our image runs the GPU3D core and shader at 800 MHz, Linux
   on this board at 1000 MHz (25 % more of every shader-bound draw). The
   switch exists (`CONFIG_YAKOGL_DRV_GPU_VIVANTE_1000MHZ`, power.rs
   `CORE_MUX`), off by default; it needs VDD_SOC at the overdrive 0.95 V,
   which Linux leaves on this board for the kexec route.
2. The compiler, for integer-heavy vertex shaders: the map line shader's
   shape (L) costs about 4 times the vendor's code.
3. The varying word UNK008A0 on main: the change measured in
   `2026-12-21-x2-gltest-9a0f677b-vsfscost` (image I) brings it to
   Linux's time or below; it is not in `7cf13d17`.
