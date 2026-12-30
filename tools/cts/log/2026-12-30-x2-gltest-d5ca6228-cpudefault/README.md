<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-x2-gltest-d5ca6228-cpudefault

commit: d5ca6228ba6082f0387771fab7033f5735f3a359

Measured on the Armadillo-X2 (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL), which stands in for the Verdin iMX8M Plus (same SoC and GPU), off the farm.

Plan #634 item x2-default, issue #34069.

The landed defaults: one nightly (`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, rust-src), `west build -p always -b armadillo_x2/mimx8ml8/a53`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, and no memory, alignment or optimisation option set by hand.
The configure prints `YakoGL: Rust target features '-strict-align'`, and `zephyr.map` takes `memcpy`, `memmove`, `memset` and `memcmp` from `libyakogl.a(yakogl_mem.o)`.
gl_test: `prj_sweep.conf`, `-DGL_TEST_ES100=ON`, `CONFIG_GC_GL_TEST_SWEEP_FIRST=0` (`tools/cts/imx8mp-gltest-build.sh`, `IMX8MP_BOARD=x2`). SEL=256 is the whole range.

Run (kexec-dev, a development run): `SEL=256 X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 BOARD_HOST=... BOARD_UART=... tools/board.sh x2 run <image> records/x2 <name>`, the console captured by board.sh from the leased bridge.

Case 16 (msaa) ran its 1x half only: no 4x EGL config is offered.

Each console ends at U-Boot's `reset cause:` line; the Linux boot after it is left out.

Verdict lines, in the order run:

## gt-default-1

- record: `20261230-2301-gt-default-1-e604fc9a`
- image sha256: `e604fc9ad7ffe6615d117106c531c8d0a4525e8e2e59e4e9b1ef14b1f0f025de`

```
board.sh x2 gt-default-1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,ff7fff00 back_after=38s (kexec-dev: a development run, never a row)
```
