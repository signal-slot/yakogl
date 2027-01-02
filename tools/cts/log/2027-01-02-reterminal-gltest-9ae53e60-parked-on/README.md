<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-02-reterminal-gltest-9ae53e60-parked-on: gl_test images PJ-on at 9ae53e60, measured on the reTerminal (CM4)

commit: 9ae53e603e9ab5d0c86462b237be3e0686d4a94d

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Records of `tools/board.sh reterminal` (records/reterminal/, gitignored) made into a slice by tools/cts/pi4-slice.py: each image's console is `<name>.console.txt`; `cases.tsv` is read from them by `tools/cts/slices.py cases`.

## PJ-on

- record: `20270102-1211-PJ-on-44ac0056`
- image sha256: `44ac005623391b5063c390f6dccd6d4e7c46eb30067c45612c9aa2a2359831e5`
- image build: V3D_BUILD=9ae53e603
- board_measured: reTerminal (CM4: Compute Module 4, BCM2711, V3D 4.2), the Raspberry Pi 4's SoC and GPU; not measured on the Raspberry Pi 4

```
board.sh reterminal PJ-on rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_case resets=0 record=absent back_after=306s measured_on=reTerminal(CM4)
```
## What ran

Plan #278 item v3d-self-start-deqp-board, issue #1209: gl_test case 283 `parkedjob`
alone, `CONFIG_YAKOGL_V3D_SELF_START=y`; the other arm is the slice
`2027-01-02-reterminal-gltest-9ae53e60-parked-off`. Each frame parks a render and queues a TFU
mipmap chain behind a slow render, then compares every pixel.

Build: `west build -p always -b rpi_4b driver/samples/zephyr/gl_test --
-DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout> -DCONFIG_V3D_GL_TEST_CASE=283
-DCONFIG_YAKOGL_V3D_TFU=y -DCONFIG_YAKOGL_V3D_SELF_START=y`, `RUSTUP_TOOLCHAIN=nightly`,
Zephyr `af17c0c8aa2a`, SDK 1.0.1.

Run: `RUN_BOUND=900 tools/board.sh reterminal run <image> records/reterminal PJ-on`, the
console over `BOARD_UART`; the root PARTUUID is replaced by `<partuuid>`. The case's
lines and the close record (the image prints the case's lines twice):

```
gl_test: parkedjob: slow render: 64 layers, 38 ms alone
gl_test: parkedjob: pixels: PASS: 0 of 139264 wrong, 0 of them the previous frame's (34 frames)
gl_test: parkedjob: path: 30 frames: 30 TFU chains queued behind a running job
gl_test: parkedjob: path: USED: the interrupt started 30 parked jobs and ran 30 queued TFU jobs
gl_test: case 283 parkedjob: PASS
slow jobs: 0 (past 1000 ms, ended; the slowest 0 ms); MMU faults: 0; recoveries: 0; hung: none
parked jobs start from the interrupt (CONFIG_YAKOGL_V3D_SELF_START): the ISR ended 110 jobs, started 33 parked jobs, ran 33 queued TFU jobs and stopped 0 times for the thread
```
