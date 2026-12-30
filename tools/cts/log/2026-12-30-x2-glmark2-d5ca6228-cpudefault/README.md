<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-x2-glmark2-d5ca6228-cpudefault

commit: d5ca6228ba6082f0387771fab7033f5735f3a359

Measured on the Armadillo-X2 (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL), which stands in for the Verdin iMX8M Plus (same SoC and GPU), off the farm.

Plan #634 item x2-default, issue #34069.

The landed defaults: one nightly (`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, rust-src), `west build -p always -b armadillo_x2/mimx8ml8/a53`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, and no memory, alignment or optimisation option set by hand.
The configure prints `YakoGL: Rust target features '-strict-align'`, and `zephyr.map` takes `memcpy`, `memmove`, `memset` and `memcmp` from `libyakogl.a(yakogl_mem.o)`.
glmark2: `CONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS=3` (a copied window is shown without waiting for VSYNC) and

`CONFIG_GLMARK2_ARGS="-b build:use-vbo=false -b buffer:update-method=map:interleave=false:update-dispersion=0.9:update-fraction=0.5:columns=200 -b terrain -b shadow -b refract -b ideas"`

Run (kexec-dev, a development run): `SEL=0x1001 X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 BOARD_HOST=... BOARD_UART=... tools/board.sh x2 run <image> records/x2 <name>`, the console captured by board.sh from the leased bridge.

CPU us per frame is `frame` (the glmark2-frame line) minus the GPU wait, on two bases, both in cases.tsv:

- counters basis: `wait.ns / frames` of the glmark2-counters line, which does not saturate. Time blocked inside a submit is not in it.
- PERF basis: `wait_us` (v0 of the glmark2-perf line, PERF page 1), which saturates at 65535 us. It is the basis of the slice `2026-12-30-x2-glmark2-10cc4fdc-cpuarms`.

"draw steps without back frame" is the sum of the glmark2-steps line without the step that holds the waits for a kick.

Each console ends at U-Boot's `reset cause:` line; the Linux boot after it is left out.

Verdict lines, in the order run:

## gm-default-1

- record: `20261230-2304-gm-default-1-e1d52812`
- image sha256: `e1d5281276417cb54e2391803e8775a77c109b558f4cf99edff8ecb40ff6a7fd`

```
board.sh x2 gm-default-1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,00000000,125c0000 back_after=113s (kexec-dev: a development run, never a row)
```

## gm-default-2

- record: `20261230-2306-gm-default-2-e1d52812`
- image sha256: `e1d5281276417cb54e2391803e8775a77c109b558f4cf99edff8ecb40ff6a7fd`

```
board.sh x2 gm-default-2 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,00000000,12620000 back_after=112s (kexec-dev: a development run, never a row)
```
