<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-am62p-glmark2-1c459e04-timer

Plan #634 item am62p-timer-run, issue #34069: what the draw step timer costs on the AM62P.

All images are built from `1c459e0430cee630d35da270a14c58c9c7db2035` (origin/main; it contains 78524b0b4) in a detached worktree, with `rustc 1.101.0-nightly (5d8fec066 2026-10-16)` (`RUSTUP_TOOLCHAIN=nightly`), `west build -p always -b verdin_am62p/am62p54/a53`, `CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`, `CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`. Every configure printed `YakoGL: Rust target features '-strict-align'`.

`-DEXTRA_CONF_FILE` with

`CONFIG_GLMARK2_ARGS="-b build:use-vbo=false -b buffer:update-method=map:interleave=false:update-dispersion=0.9:update-fraction=0.5:columns=200 -b terrain -b shadow -b refract -b ideas"`

Arm timer-on is the default (`CONFIG_YAKOGL_DRAW_STEP_STATS=y`), arm timer-off adds `-DCONFIG_YAKOGL_DRAW_STEP_STATS=n`. `CONFIG_YAKOGL_DRAW_STEP_PMU` is off in both.

Run on the Verdin AM62P: `BOARD_BOOT=uboot-mmc BOARD_HOST=... BOARD_UART=... tools/board.sh am62p run <image> records/am62p/timer <name>`, the console captured by board.sh from the leased bridge.

cases.tsv: the value is the glmark2-frame line's `frame`. `frame-waits` in the detail is `frame` less the glmark2-counters line's `wait.ns` per frame: without the timer there is no glmark2-steps line, so no `back frame` time to take out of `gl`, and the counters' GPU waits are what both arms print. `steps sum absent` is the timer-off build's `glmark2-steps: ... absent`.

Verdict lines, in the order run (on, off, off, on):

- gm-on-1: record `20261231-0427-gm-on-1-6faf75bb`, image sha256 `6faf75bbd16a8b09c71d1c462c6c641001b3f07082fc46c39096434ccd0aa424`
- gm-off-1: record `20261231-0432-gm-off-1-71a08682`, image sha256 `71a08682f26928fa8ea1238ee0ba8b47ddef06835b63d332c4a1e5b67b70b4a5`
- gm-off-2: record `20261231-0435-gm-off-2-71a08682`, image sha256 `71a08682f26928fa8ea1238ee0ba8b47ddef06835b63d332c4a1e5b67b70b4a5`
- gm-on-2: record `20261231-0438-gm-on-2-6faf75bb`, image sha256 `6faf75bbd16a8b09c71d1c462c6c641001b3f07082fc46c39096434ccd0aa424`

```
board.sh am62p gm-on-1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f00dd,6118003f,00258320 back_after=153s unsupported=0
board.sh am62p gm-off-1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f00e6,6118003f,00258320 back_after=143s unsupported=0
board.sh am62p gm-off-2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f00e6,6118003f,00258320 back_after=151s unsupported=0
board.sh am62p gm-on-2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f00dd,6118003f,00258320 back_after=139s unsupported=0
```
