<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-am62p-glmark2-9a2b367c-cpuarms

commit: 9a2b367cdd9ecd099ed8880053e9dd89ecdff5d5

Plan #634 item run-am62p, issue #34069: does the unaligned Rust build lower the CPU time per frame on the Verdin AM62P?

All images are built from the commit above with one nightly (`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, rust-src), `west build -p always -b verdin_am62p/am62p54/a53`, `CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`, `CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n` and

`CONFIG_GLMARK2_ARGS="-b build:use-vbo=false -b buffer:update-method=map:interleave=false:update-dispersion=0.9:update-fraction=0.5:columns=200 -b terrain -b shadow -b refract -b ideas"`

Arm uasp adds `CONFIG_YAKOGL_RUST_UNALIGNED=y` and `CONFIG_SPEED_OPTIMIZATIONS=y` through `-DEXTRA_CONF_FILE`.
The arms sp (`CONFIG_SPEED_OPTIMIZATIONS=y`) and ua (`CONFIG_YAKOGL_RUST_UNALIGNED=y`) were configured, not built or run: their `.config` is identical to that of base and of uasp, because the SDK already selects `CONFIG_SPEED_OPTIMIZATIONS` for an image with C++ exceptions. The difference between the two images is the unaligned Rust build alone.

CPU us per frame in cases.tsv, one rule per scene:

- buffer and ideas (no fence wait in any run): `frame` of the glmark2-frame line;
- build, terrain, shadow and refract: `gl` - `back frame` (glmark2-steps) + `show` + `other`. `back frame` and `swap` hold the polled fence waits; they also hold the CPU work of submitting, so this value is slightly low.

Run: `BOARD_BOOT=uboot-mmc BOARD_HOST=... BOARD_UART=... tools/board.sh am62p run <image> records/am62p/cpuarms <name>`, the console captured by board.sh from the leased bridge.

Verdict lines, in the order run:

- gm-base-1: record `20261230-1700-gm-base-1-181162d1`, image sha256 `181162d14cd47b99c81501879e48a901d90bc384ff6220771fcd1221a698a931`
- gm-uasp-1: record `20261230-1704-gm-uasp-1-2b02f684`, image sha256 `2b02f684e1f815be0ec2f62683db431f071ad23992f59df1a485b967092e2070`
- gm-uasp-2: record `20261230-1707-gm-uasp-2-2b02f684`, image sha256 `2b02f684e1f815be0ec2f62683db431f071ad23992f59df1a485b967092e2070`
- gm-base-2: record `20261230-1710-gm-base-2-181162d1`, image sha256 `181162d14cd47b99c81501879e48a901d90bc384ff6220771fcd1221a698a931`

```
board.sh am62p gm-base-1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f00d1,6118003f,00258320 back_after=148s unsupported=0
board.sh am62p gm-uasp-1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f00d0,6118003f,00258320 back_after=146s unsupported=0
board.sh am62p gm-uasp-2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f00d0,6118003f,00258320 back_after=153s unsupported=0
board.sh am62p gm-base-2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f00d0,6118003f,00258320 back_after=148s unsupported=0
```
