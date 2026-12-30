<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-reterminal-gltest-a0d82e11-cpuarms: gltest in the arms of issue #34069, measured on the reTerminal (CM4)

commit: a0d82e1192f77d28c5ee82a3d4fca2b3ad048dd6

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Plan #634 item run-reterminal, issue #34069. Images: `driver/samples/zephyr/gl_test` for `rpi_4b`, both arms with one nightly (`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, rust-src); arm uasp adds `-DEXTRA_CONF_FILE` with `CONFIG_YAKOGL_RUST_UNALIGNED=y` and `CONFIG_SPEED_OPTIMIZATIONS=y`.
Arms sp (CONFIG_SPEED_OPTIMIZATIONS=y) and ua (CONFIG_YAKOGL_RUST_UNALIGNED=y) were not run: not asked for on gl_test in this session.

Each boot: `RUN_BOUND=1200 tools/board.sh reterminal run <image> records/reterminal <name>`, the console over `BOARD_UART`. Verdict lines, in the order run:

## GT-base: arm base, run 1

- record: `20261230-0716-GT-base-8cf4930b`
- image sha256: `8cf4930b748c59d8798c06a133613798607d823cc406a9c66ce54becadf467e0`
- image build: V3D_BUILD=a0d82e119

```
board.sh reterminal GT-base rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=305s measured_on=reTerminal(CM4)
```

## GT-uasp: arm uasp, run 1

- record: `20261230-0721-GT-uasp-ab08d32e`
- image sha256: `ab08d32e7e8b82ba7b2c46dc77f3fd28415c3b049f01e9fa966e78695e66a59d`
- image build: V3D_BUILD=a0d82e119

```
board.sh reterminal GT-uasp rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=306s measured_on=reTerminal(CM4)
```
