<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-x2-gltest-22d5bd20

commit: 22d5bd20856612c3d8865c8cd10df1be3c5914f7

Measured on the Armadillo-X2 (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL), which stands in for the Verdin iMX8M Plus (same SoC and GPU), off the farm.

Plan #634 item x2-ideas-run, issue #34069.

The commit is origin/main's tip when the images were built. It holds the four per-draw changes of the Vivante back end that the session follows: cb5132339 (one colour target), 00434b848 (texture state key), 918c3865b (draw-state keys as whole arrays) and 2114085f1 (uniform-buffer reads once a stream).

Build: nightly `rustc 1.101.0-nightly (5d8fec066 2026-10-16)` with rust-src, `west build -p always -b armadillo_x2/mimx8ml8/a53`, Zephyr af17c0c8aa2a, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, no memory, alignment or optimisation option set by hand. The configure prints `YakoGL: Rust target features '-strict-align'`.
gl_test: `prj_sweep.conf`, `-DGL_TEST_ES100=ON`, `CONFIG_GC_GL_TEST_SWEEP_FIRST=0` (`tools/cts/imx8mp-gltest-build.sh`, `IMX8MP_BOARD=x2`). SEL=256 is the whole range.

Run (kexec-dev, a development run): `SEL=256 X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 BOARD_HOST=... tools/board.sh x2 run <image> records/x2 <name>`.

The console was captured from the leased serial bridge by the farm's serial tool, not by board.sh: that tool held the bridge's one client, so `BOARD_UART` was unset. The lines carry no host time stamps, and carriage returns are removed. Each console ends at U-Boot's `reset cause:` line; the Linux boot after it is left out.

Case 16 (msaa) ran its 1x half only: no 4x EGL config is offered. The console has no `recovering the GPU (` line.

## gt-default-1

- record: `20261231-1643-gt-22d5bd20-5e672921`
- image sha256: `5e672921f37ae01a9fb0c66787c3c416499d983c1f38317e010fd238badf3c73`

```
board.sh x2 gt-22d5bd20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,ff7fff00 back_after=38s (kexec-dev: a development run, never a row)
```
