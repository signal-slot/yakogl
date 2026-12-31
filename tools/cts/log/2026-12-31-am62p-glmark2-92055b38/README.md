<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-am62p-glmark2-92055b38

Plan #634 item am62p-draw-run, issue #34069: the glmark2 scenes on the AM62P after the per-draw savings.

All images are built from `92055b38164c03846b8fbc93f8183f06a69eaed5` (origin/main) in a detached worktree, with `rustc 1.101.0-nightly (5d8fec066 2026-10-16)` (`RUSTUP_TOOLCHAIN=nightly`), `west build -p always -b verdin_am62p/am62p54/a53`, `CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`, `CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`. No memory or alignment option is set by hand. Every configure printed `YakoGL: Rust target features '-strict-align'`.

`git merge-base --is-ancestor` holds for `1c459e043`, `dcd905fa5` (the counters line's `wait.ns`; the item names it by its branch commit `c6772e563`, which is not on main), `fba559bdd` (packed state words kept), `1b32eaedb` (item pvr-host-uniforms) and `f92d185ac` (item pvr-put-words).

The glmark2 image has `-DEXTRA_CONF_FILE` with the options of `2026-12-31-am62p-glmark2-1c459e04-timer`, the slice to compare with (its arm timer-on, today's default):

`CONFIG_GLMARK2_ARGS="-b build:use-vbo=false -b buffer:update-method=map:interleave=false:update-dispersion=0.9:update-fraction=0.5:columns=200 -b terrain -b shadow -b refract -b ideas"`

Run on the Verdin AM62P: `BOARD_BOOT=uboot-mmc BOARD_HOST=... BOARD_UART=... tools/board.sh am62p run <image> <records dir> <name>`, the console captured by board.sh from the leased bridge.

cases.tsv: the value is the glmark2-frame line's `frame`. `frame-waits` in the detail is `frame` less the glmark2-counters line's `wait.ns` per frame, the CPU time of a frame. `steps` is the glmark2-steps line.

The panel was watched through the board's camera: buffer, shadow, refract and ideas during gm-1, terrain during gm-2, each drawn as that scene. Both consoles report `GPU resets 0` and `wait_timeouts 0`. Both hold the fence re-post warnings in terrain (`render: fence ... not moved at 20 ms, re-posted`), as the compared slice's console does.

- gm-1: record `20261231-1447-gm-1-37b3e711`, image sha256 `37b3e711ab4189a70f4d160bd4a0ba4bdef43b9b15bac8fbe3374d08787febd7`
- gm-2: record `20261231-1451-gm-2-37b3e711`, image sha256 `37b3e711ab4189a70f4d160bd4a0ba4bdef43b9b15bac8fbe3374d08787febd7`

Verdict lines, in the order run:

```
board.sh am62p gm-1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f00de,6118003f,00258320 back_after=149s unsupported=0
board.sh am62p gm-2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f00de,6118003f,00258320 back_after=147s unsupported=0
```
