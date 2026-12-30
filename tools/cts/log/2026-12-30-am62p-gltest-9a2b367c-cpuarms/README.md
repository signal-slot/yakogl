<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-am62p-gltest-9a2b367c-cpuarms

commit: 9a2b367cdd9ecd099ed8880053e9dd89ecdff5d5

Plan #634 item run-am62p, issue #34069: gl_test's default case list with and without the unaligned Rust build and the optimised C library.

Both images are built from the commit above with one nightly (`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, rust-src), `west build -p always -b verdin_am62p/am62p54/a53`, `CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`, `CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`.
Arm uasp adds `CONFIG_YAKOGL_RUST_UNALIGNED=y` and `CONFIG_SPEED_OPTIMIZATIONS=y` through `-DEXTRA_CONF_FILE`. In base `CONFIG_SPEED_OPTIMIZATIONS` is off: the C library is the size-optimised one.

Run: `BOARD_BOOT=uboot-mmc BOARD_HOST=... BOARD_UART=... tools/board.sh am62p run <image> records/am62p/cpuarms <name>`, the console captured by board.sh from the leased bridge.

The first start of gt-uasp-1 ended before the reboot (`the UART capture ended at once (bridge busy or unreachable)`, rc 3): the image was not booted then. The run below is its first and only boot.

Verdict lines, in the order run:

- gt-base-1: record `20261230-1713-gt-base-1-fdcb329f`, image sha256 `fdcb329f0d5b39237c8819189055920b768be10c126b9ceea1b2cf9713f88e3e`
- gt-uasp-1: record `20261230-1715-gt-uasp-1-b2ce23aa`, image sha256 `b2ce23aa3201a56d0172f82eb792c35f989fb43fd1c11645dac719f2b2343385`

```
board.sh am62p gt-base-1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=97s
board.sh am62p gt-uasp-1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=87s
```
