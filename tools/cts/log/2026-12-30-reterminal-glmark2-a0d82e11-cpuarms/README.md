<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-reterminal-glmark2-a0d82e11-cpuarms: glmark2 in the arms of issue #34069, measured on the reTerminal (CM4)

commit: a0d82e1192f77d28c5ee82a3d4fca2b3ad048dd6

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

Plan #634 item run-reterminal, issue #34069. Images: `driver/samples/zephyr/glmark2` for `rpi_4b`, both arms with one nightly (`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, rust-src); arm uasp adds `-DEXTRA_CONF_FILE` with `CONFIG_YAKOGL_RUST_UNALIGNED=y` and `CONFIG_SPEED_OPTIMIZATIONS=y`.
Arms sp (CONFIG_SPEED_OPTIMIZATIONS=y) and ua (CONFIG_YAKOGL_RUST_UNALIGNED=y) were not run: the SDK defaults a C++ exceptions image to CONFIG_SPEED_OPTIMIZATIONS=y, so sp's .config is byte-identical to base's and ua's to uasp's (sha256 compared after configuring all four).

`CONFIG_GLMARK2_ARGS="-b build:use-vbo=false -b buffer:update-method=map:interleave=false:update-dispersion=0.9:update-fraction=0.5:columns=200 -b terrain -b shadow -b refract -b ideas"`

CPU us per frame = `frame` (glmark2-frame) - `wait.ns` / (1000 * `frames`) (glmark2-counters), `wait.untimed` 0 in every row. A TFU job run from the OSAL's `completed()` poll spins outside `wait.ns` and so counts as CPU time; the `tfu` of frame 10 in each `cases.tsv` detail shows its size (terrain, refract).

Each boot: `RUN_BOUND=1200 tools/board.sh reterminal run <image> records/reterminal <name>`, the console over `BOARD_UART`. Verdict lines, in the order run:

## GM-base-1: arm base, run 1

- record: `20261230-0702-GM-base-1-c729dfa0`
- image sha256: `c729dfa09eb9111704686ecc8656ae04261ca272df63d7d198852532e806aaf4`
- image build: YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=a0d82e119

```
board.sh reterminal GM-base-1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0072,6118003f,00258320 back_after=190s measured_on=reTerminal(CM4) unsupported=0
```

## GM-uasp-1: arm uasp, run 1

- record: `20261230-0706-GM-uasp-1-9892c43f`
- image sha256: `9892c43feeff0834d99d12845c84ddbe99a07bf74edfd8fc2378a7264b9707ee`
- image build: YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=a0d82e119

```
board.sh reterminal GM-uasp-1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0073,6118003f,00258320 back_after=190s measured_on=reTerminal(CM4) unsupported=0
```

## GM-uasp-2: arm uasp, run 2

- record: `20261230-0709-GM-uasp-2-9892c43f`
- image sha256: `9892c43feeff0834d99d12845c84ddbe99a07bf74edfd8fc2378a7264b9707ee`
- image build: YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=a0d82e119

```
board.sh reterminal GM-uasp-2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0073,6118003f,00258320 back_after=189s measured_on=reTerminal(CM4) unsupported=0
```

## GM-base-2: arm base, run 2

- record: `20261230-0712-GM-base-2-c729dfa0`
- image sha256: `c729dfa09eb9111704686ecc8656ae04261ca272df63d7d198852532e806aaf4`
- image build: YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=a0d82e119

```
board.sh reterminal GM-base-2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0075,6118003f,00258320 back_after=189s measured_on=reTerminal(CM4) unsupported=0
```
