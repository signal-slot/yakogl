<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 gl_test before the tiled-storage change, at 89192e49

Plan #583 (issue #24, #1204), item x2-baseline-gltest. **Measured on the
Armadillo-X2** (Atmark AX2210, i.MX 8M Plus, Vivante GC7000UL, Armadillo Base
OS 3.24, U-Boot 2020.04-at30) **in place of the Verdin iMX8M Plus** (same SoC
and GPU), which is away. Boot form `uboot-mmc`: one U-Boot one-shot from the
eMMC, the next boot Linux. Run: 2026-12-24, about 08:26 UTC.

Image: gl_test, default case list, built from a clean checkout of origin/main
`89192e491192` (`west build -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/gl_test
-- -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`), zephyr.bin sha256
`7b384b853953bda1423ecbf64ee1de62022f187aa2612ad17dbe477be96bb913`, 3311280
bytes, marker `gc_wdog_arm: armed` once, `tools/x2-image-preflight.py` PASS.
The derived tiled twin is still active in this commit: this is the "before"
slice for the tiled-storage plan.

Commands: `BOARD_BOOT=uboot-mmc X2_KEEP_KEY=1 tools/board.sh x2 status`,
`install` (environment saved, UNDO printed), `run`, `uninstall` (bootcmd
restored, status: hook absent).

Runner verdict:

```
board.sh x2 zephyr rc=4 verdict=bad_record boot=uboot-mmc row boot_verdict=cycled result=record:CASE resets=unread record=594b010e,ffff0107,ffff0031 back_after=48s uptime=19s
```

`bad_record` is the runner's reading of the CASE record's status field, the
same as in the earlier X2 gl_test slices; the board ran once and came back.

Console result:

```
gl_test: all: 0 of 49 cases failed (49 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 1 skipped, first skip case 16); precompiled hits 0, compiler runs 216
I: gc_gl_test: PASS
```

`console.txt` is the serial lease's text from the hook line to the image
reset; CR and NUL removed, `yk-record:` progress lines left out.
`cases.tsv` is written by `python3 -I tools/cts/slices.py cases`.
