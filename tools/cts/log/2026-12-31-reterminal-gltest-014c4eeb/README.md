<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-reterminal-gltest-014c4eeb: gl_test after the V3D 4.2 per-draw savings, measured on the reTerminal (CM4)

commit: 014c4eebe870b6347c78a908e63dd3ea014467bb

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Plan #634 item reterminal-draw-run, issue #34069. One image: `driver/samples/zephyr/gl_test` for `rpi_4b`, default build and default case list, Zephyr af17c0c8aa2a, sha256 `47f2fc3625fb71e1419e416003f3fb553e466185539667b76ed0796c8cface74`, build stamp `V3D_BUILD=014c4eebe`. One boot:

`RUN_BOUND=1200 tools/board.sh reterminal run <image> records/reterminal <name>`, the console over `BOARD_UART`.

```
board.sh reterminal GT-run1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=305s measured_on=reTerminal(CM4)
```

```
15:02:47 gl_test: all: 0 of 13 cases failed (13 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 0 skipped, first skip case -1); precomp
15:02:47 gl_test: all: 0 of 13 cases failed (13 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 30
15:02:47 slow jobs: 0 (past 1000 ms, ended; the slowest 0 ms); MMU faults: 0; recoveries: 0; hung: none
```
