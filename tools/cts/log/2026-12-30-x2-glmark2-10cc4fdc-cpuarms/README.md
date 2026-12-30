<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-x2-glmark2-10cc4fdc-cpuarms

commit: 10cc4fdc7e6b29bea17192c64f72916a026a940e

Measured on the Armadillo-X2 (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL), which stands in for the Verdin iMX8M Plus (same SoC and GPU), off the farm.

Plan #634 item run-x2, issue #34069.

All images are built from the commit above with one nightly (`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, rust-src), `west build -p always -b armadillo_x2/mimx8ml8/a53`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`.
Arm uasp adds `CONFIG_YAKOGL_RUST_UNALIGNED=y` and `CONFIG_SPEED_OPTIMIZATIONS=y` through `-DEXTRA_CONF_FILE`.
All four arms were built. sp (`CONFIG_SPEED_OPTIMIZATIONS=y`) is byte-identical to base, and ua (`CONFIG_YAKOGL_RUST_UNALIGNED=y`) to uasp: the SDK already selects `CONFIG_SPEED_OPTIMIZATIONS` for an image with C++ exceptions. So two images were run, and their difference is the unaligned Rust build alone.

`CONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS=3` (a copied window is shown without waiting for VSYNC) and

`CONFIG_GLMARK2_ARGS="-b build:use-vbo=false -b buffer:update-method=map:interleave=false:update-dispersion=0.9:update-fraction=0.5:columns=200 -b terrain -b shadow -b refract -b ideas"`

CPU us per frame = `frame` (the glmark2-frame line) - `wait_us` (v0 of the glmark2-perf line, PERF page 1, asked for with SEL=0x1001). `wait_us` is every fence wait of the back end; it includes no display wait, and it saturates at 65535 us.

At 800x600 terrain waits longer than that for the GPU, so its `frame - wait_us` is only an upper bound. Terrain therefore also ran alone at 400x300 (`CONFIG_GLMARK2_SIZE="400x300"`, `-b terrain`, the runs ts-*; case names with `size=400x300`), where the wait fits; their uasp image was given `CONFIG_YAKOGL_RUST_UNALIGNED=y` alone, `CONFIG_SPEED_OPTIMIZATIONS=y` being its default. "draw steps without back frame" in cases.tsv is the sum of the glmark2-steps line without the step that holds the waits for a kick.

Run (kexec-dev, a development run): `SEL=0x1001 X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 BOARD_HOST=... BOARD_UART=... tools/board.sh x2 run <image> records/x2 <name>`, the console captured by board.sh from the leased bridge.

Each console ends at U-Boot's `reset cause:` line; the Linux boot after it is left out.

Verdict lines, in the order run:

## gm-base-1: arm base, run 1

- record: `20261230-0808-gm-base-1-c609bc17`
- image sha256: `c609bc1786e6c37849cfa7637485e0e188921e806b1c4946a46905a0c0f2dba5`

```
board.sh x2 gm-base-1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,00000000,125b0000 back_after=113s (kexec-dev: a development run, never a row)
```

## gm-uasp-1: arm uasp, run 1

- record: `20261230-0810-gm-uasp-1-a2c94b08`
- image sha256: `a2c94b087504e3b55c2094827f82ccd843a74c3421be7dbd6fcd0ca96cf3a911`

```
board.sh x2 gm-uasp-1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,00000000,12650000 back_after=113s (kexec-dev: a development run, never a row)
```

## gm-uasp-2: arm uasp, run 2

- record: `20261230-0812-gm-uasp-2-a2c94b08`
- image sha256: `a2c94b087504e3b55c2094827f82ccd843a74c3421be7dbd6fcd0ca96cf3a911`

```
board.sh x2 gm-uasp-2 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,00000000,125c0000 back_after=108s (kexec-dev: a development run, never a row)
```

## gm-base-2: arm base, run 2

- record: `20261230-0814-gm-base-2-c609bc17`
- image sha256: `c609bc1786e6c37849cfa7637485e0e188921e806b1c4946a46905a0c0f2dba5`

```
board.sh x2 gm-base-2 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,00000000,125c0000 back_after=113s (kexec-dev: a development run, never a row)
```

## ts-base-1: arm base, run 1

- record: `20261230-0817-ts-base-1-e2dd57b9`
- image sha256: `e2dd57b908af0e2a927b80adbc98ad2ba1a9c70a15247d7027b0e22faf118c49`

```
board.sh x2 ts-base-1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,031cb3a2,c92a12f9 back_after=59s (kexec-dev: a development run, never a row)
```

## ts-uasp-1: arm uasp, run 1

- record: `20261230-0818-ts-uasp-1-5b81bc8a`
- image sha256: `5b81bc8af282c03d1121dca3f8fe478cdf074d2800976988319b87b943f50f1c`

```
board.sh x2 ts-uasp-1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,031cb33e,c8ac12ed back_after=58s (kexec-dev: a development run, never a row)
```

## ts-uasp-2: arm uasp, run 2

- record: `20261230-0819-ts-uasp-2-5b81bc8a`
- image sha256: `5b81bc8af282c03d1121dca3f8fe478cdf074d2800976988319b87b943f50f1c`

```
board.sh x2 ts-uasp-2 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,031cb399,c8ed12f7 back_after=58s (kexec-dev: a development run, never a row)
```

## ts-base-2: arm base, run 2

- record: `20261230-0821-ts-base-2-e2dd57b9`
- image sha256: `e2dd57b908af0e2a927b80adbc98ad2ba1a9c70a15247d7027b0e22faf118c49`

```
board.sh x2 ts-base-2 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PERF resets=0 record=594b0c01,031cb302,c8b812ea back_after=59s (kexec-dev: a development run, never a row)
```
