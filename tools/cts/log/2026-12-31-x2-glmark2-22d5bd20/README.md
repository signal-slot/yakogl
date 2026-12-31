<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-x2-glmark2-22d5bd20

commit: 22d5bd20856612c3d8865c8cd10df1be3c5914f7

Measured on the Armadillo-X2 (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL), which stands in for the Verdin iMX8M Plus (same SoC and GPU), off the farm.

Plan #634 item x2-ideas-run, issue #34069.

The commit is origin/main's tip when the images were built. It holds the four per-draw changes of the Vivante back end that the session follows: cb5132339 (one colour target), 00434b848 (texture state key), 918c3865b (draw-state keys as whole arrays) and 2114085f1 (uniform-buffer reads once a stream).

Build: nightly `rustc 1.101.0-nightly (5d8fec066 2026-10-16)` with rust-src, `west build -p always -b armadillo_x2/mimx8ml8/a53`, Zephyr af17c0c8aa2a, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, no memory, alignment or optimisation option set by hand. The configure prints `YakoGL: Rust target features '-strict-align'`.
glmark2: `CONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS=3` and

`CONFIG_GLMARK2_ARGS="-b build:use-vbo=false -b buffer:update-method=map:interleave=false:update-dispersion=0.9:update-fraction=0.5:columns=200 -b buffer:update-method=subdata:interleave=false:update-dispersion=0.9:update-fraction=0.5:columns=200 -b terrain -b ideas"`

Window path: the 800x600 window is neither the panel's size nor a view, so EGL double-buffers it and `board_show` copies it into one of three 1920x1080 screen buffers, without waiting for VSYNC (the flip is in the swap time, the wait is not). It is not scanned in place. Linux left HDMI at 1920x1080 and the image adopted that LCDIF.

Run (kexec-dev, a development run), two boots of one image: `SEL=0x1001 X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 BOARD_HOST=... tools/board.sh x2 run <image> records/x2 <name>`.

The console was captured from the leased serial bridge by the farm's serial tool, not by board.sh: that tool held the bridge's one client, so `BOARD_UART` was unset. The lines carry no host time stamps, and carriage returns are removed. Each console ends at U-Boot's `reset cause:` line; the Linux boot after it is left out.

Because board.sh had no console, its verdict lines say `resets=unread`. Both consoles cover the GPU's bring-up, hold no `recovering the GPU (` line, and end with `GPU resets 0` and `draws refused 0`.

Pictures were judged from the image's own readback lines only; no camera or screen capture was used.

## gm-default-1

- record: `20261231-1645-gm-22d5bd20-1-db80fb38`
- image sha256: `db80fb38e4da5d50d7f72b9dd6d8cef9999a459724ef466e413686f8e6467733`

```
board.sh x2 gm-22d5bd20-1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=unread record=594b0c01,00000000,12830000 back_after=96s (kexec-dev: a development run, never a row)
```

## gm-default-2

- record: `20261231-1647-gm-22d5bd20-2-db80fb38`
- image sha256: `db80fb38e4da5d50d7f72b9dd6d8cef9999a459724ef466e413686f8e6467733`

```
board.sh x2 gm-22d5bd20-2 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=unread record=594b0c01,00000000,12820000 back_after=100s (kexec-dev: a development run, never a row)
```
