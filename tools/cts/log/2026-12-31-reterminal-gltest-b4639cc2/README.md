<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-reterminal-gltest-b4639cc2: gl_test after the V3D 4.2 per-draw savings, measured on the reTerminal (CM4)

commit: b4639cc2ee3bf1499d0143c9ee1982407542759b

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Plan #634 item reterminal-draw-run, issue #34069. One image: `driver/samples/zephyr/gl_test` for `rpi_4b`, default build and default case list, `rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, Zephyr af17c0c8aa2a, sha256 `34daa8c58dcf7b5598375a928b398f328d7c05fa5db1634bd789fec213d71360`. One boot:

`RUN_BOUND=1200 tools/board.sh reterminal run <image> records/reterminal GT-1`, the console over `BOARD_UART`.

```
board.sh reterminal GT-1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=307s measured_on=reTerminal(CM4)
```

```
22:26:09 gl_test: all: 0 of 13 cases failed (13 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 30
22:26:10 slow jobs: 0 (past 1000 ms, ended; the slowest 0 ms); MMU faults: 0; recoveries: 0; hung: none
```
