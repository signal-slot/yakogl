<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-am62p-gltest-1c459e04

Plan #634 item am62p-timer-run, issue #34069: gl_test's default case list on the AM62P's default build (unaligned Rust build, draw step timer on).

All images are built from `1c459e0430cee630d35da270a14c58c9c7db2035` (origin/main; it contains 78524b0b4) in a detached worktree, with `rustc 1.101.0-nightly (5d8fec066 2026-10-16)` (`RUSTUP_TOOLCHAIN=nightly`), `west build -p always -b verdin_am62p/am62p54/a53`, `CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`, `CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`. Every configure printed `YakoGL: Rust target features '-strict-align'`.

Run on the Verdin AM62P: `BOARD_BOOT=uboot-mmc BOARD_HOST=... BOARD_UART=... tools/board.sh am62p run <image> records/am62p/timer <name>`, the console captured by board.sh from the leased bridge.

The image was run twice. gt-1's serial capture lost a stretch of bytes after case 41's third check, and with it the lines of cases 42, 43 and 45 to 49 (its `gl_test: all:` line reports no failure and no skip). gt-2 is the same image run again; its console names every case, and it is the one in this slice and in cases.tsv.

- gt-1: record `20261231-0441-gt-1-d258fd8a`
- gt-2: record `20261231-0445-gt-2-d258fd8a`
- image sha256 of both `d258fd8ae3ae472597851ba274a9a9b8dc5c15db6590430c0c8203fb9ab030f7`

Verdict lines, in the order run:

```
board.sh am62p gt-1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=92s
board.sh am62p gt-2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=91s
```
