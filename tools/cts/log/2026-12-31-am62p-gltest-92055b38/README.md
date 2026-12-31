<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-am62p-gltest-92055b38

Plan #634 item am62p-draw-run, issue #34069: gl_test's default case list on the AM62P's default build.

All images are built from `92055b38164c03846b8fbc93f8183f06a69eaed5` (origin/main) in a detached worktree, with `rustc 1.101.0-nightly (5d8fec066 2026-10-16)` (`RUSTUP_TOOLCHAIN=nightly`), `west build -p always -b verdin_am62p/am62p54/a53`, `CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`, `CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`. No memory or alignment option is set by hand. Every configure printed `YakoGL: Rust target features '-strict-align'`.

`git merge-base --is-ancestor` holds for `1c459e043`, `dcd905fa5` (the counters line's `wait.ns`; the item names it by its branch commit `c6772e563`, which is not on main), `fba559bdd` (packed state words kept), `1b32eaedb` (item pvr-host-uniforms) and `f92d185ac` (item pvr-put-words).

Run on the Verdin AM62P: `BOARD_BOOT=uboot-mmc BOARD_HOST=... BOARD_UART=... tools/board.sh am62p run <image> <records dir> <name>`, the console captured by board.sh from the leased bridge.

- gt-1: record `20261231-1443-gt-1-a5f17178`, image sha256 `a5f17178b48b87d26c2ca84be93eb89d063adea448027b7975e1865f19b491fe`

Verdict lines, in the order run:

```
board.sh am62p gt-1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=98s
```
