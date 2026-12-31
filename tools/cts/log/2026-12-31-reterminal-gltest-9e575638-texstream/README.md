<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-reterminal-gltest-9e575638-texstream: what a streamed texture update costs on V3D 4.2 (issue #34069)

commit: 9e5756380248852fd7101d51d7adf69b1dcb6500

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Plan #634 item stream-base-run, issue #34069. One image: `driver/samples/zephyr/gl_test` for `rpi_4b`, `-DCONFIG_V3D_GL_TEST_CASES="269"`, the default build (`CONFIG_YAKOGL_RUST_UNALIGNED` off, `CONFIG_SIZE_OPTIMIZATIONS=y`, `CONFIG_YAKOGL_V3D_TFU` off). Zephyr af17c0c8aa2a. Image sha256 `bdd91b652bc6b6503a651a2e1e3aedb34584c570f3d6d1b82bb8af8b025c0f49`, build stamp `V3D_BUILD=9e5756380`. The image ran twice, one boot each:

`RUN_BOUND=420 tools/board.sh reterminal run <image> records/reterminal <name>`, the console over `BOARD_UART`.

## Run 1 (TS-run1.console.txt)

```
board.sh reterminal TS-run1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=306s measured_on=reTerminal(CM4)
```

```
03:11:26 gl_test: texstream: atlas-32: 60 frames, cpu 14278 us/frame, gpu wait 15 us/frame (60 waits), frame 14293 us
03:11:26 gl_test: texstream: full-512: 60 frames, cpu 1483 us/frame, gpu wait 14 us/frame (60 waits), frame 1497 us
03:11:27 gl_test: texstream: atlas-midframe: 60 frames, cpu 14138 us/frame, gpu wait 21 us/frame (60 waits), frame 14159 us
03:11:27 gl_test: case 269 texstream: PASS
03:11:27 slow jobs: 0 (past 1000 ms, ended; the slowest 0 ms); MMU faults: 0; recoveries: 0; hung: none
```

## Run 2 (TS-run2.console.txt)

```
board.sh reterminal TS-run2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=306s measured_on=reTerminal(CM4)
```

```
03:16:55 gl_test: texstream: atlas-32: 60 frames, cpu 14279 us/frame, gpu wait 15 us/frame (60 waits), frame 14294 us
03:16:55 gl_test: texstream: full-512: 60 frames, cpu 1493 us/frame, gpu wait 14 us/frame (60 waits), frame 1507 us
03:16:56 gl_test: texstream: atlas-midframe: 60 frames, cpu 14140 us/frame, gpu wait 21 us/frame (60 waits), frame 14161 us
03:16:56 gl_test: case 269 texstream: PASS
03:16:57 slow jobs: 0 (past 1000 ms, ended; the slowest 0 ms); MMU faults: 0; recoveries: 0; hung: none
```
