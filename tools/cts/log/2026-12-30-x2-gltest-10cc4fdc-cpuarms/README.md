<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-x2-gltest-10cc4fdc-cpuarms

commit: 10cc4fdc7e6b29bea17192c64f72916a026a940e

Measured on the Armadillo-X2 (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL), which stands in for the Verdin iMX8M Plus (same SoC and GPU), off the farm.

Plan #634 item run-x2, issue #34069.

All images are built from the commit above with one nightly (`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, rust-src), `west build -p always -b armadillo_x2/mimx8ml8/a53`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`. gl_test: `prj_sweep.conf`, `-DGL_TEST_ES100=ON`, `CONFIG_GC_GL_TEST_SWEEP_FIRST=0`.
Arm uasp adds `CONFIG_YAKOGL_RUST_UNALIGNED=y` and `CONFIG_SPEED_OPTIMIZATIONS=y` through `-DEXTRA_CONF_FILE`.
In base the four memory functions are the byte loops of the size-optimised C library; in uasp they are the optimised ones.

Run (kexec-dev, a development run): `SEL=256 X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 BOARD_HOST=... BOARD_UART=... tools/board.sh x2 run <image> records/x2 <name>`, the console captured by board.sh from the leased bridge. SEL=256 is the whole range.

Case 44 (es3hdr) fails the same way in both arms: `glTexImage2D` of an 8x8 RGBA16F texture answers GL_OUT_OF_MEMORY, "storage off the owned layout's alignment". It is a defect of this commit, not of an arm: daf5c4660, later on main, allocates owned storage on its layout's alignment.

Each console ends at U-Boot's `reset cause:` line; the Linux boot after it is left out.

Verdict lines, in the order run:

## gt-base-1: arm base, run 1

- record: `20261230-0822-gt-base-1-70d0f8e7`
- image sha256: `70d0f8e741cfbd4e7f7964fa79deffb629af2c85252881435d19a6c4806daf7b`

```
board.sh x2 gt-base-1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,ef7f2c01 back_after=35s (kexec-dev: a development run, never a row)
```

## gt-uasp-1: arm uasp, run 1

- record: `20261230-0823-gt-uasp-1-379b4182`
- image sha256: `379b4182895a563335aa366ec9a6b4a13aa1231e296f901ad312f6222660d4bb`

```
board.sh x2 gt-uasp-1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,ef7f2c01 back_after=39s (kexec-dev: a development run, never a row)
```
