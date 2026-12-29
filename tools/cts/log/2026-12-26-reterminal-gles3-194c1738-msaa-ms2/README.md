<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-26-reterminal-gles3-194c1738-msaa-ms2: Pi 4 dEQP-GLES3 msaa-ms2 at 194c1738, measured on the reTerminal (CM4)

commit: 194c17389ebf713927c3072031d1702cf873016a

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-26-reterminal-pi4-gles3-194c1738-msaa-ms2` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Plan #592, item `rt-msaa-run3`: image MS2 of `tools/cts/reterminal-msaa-tree.txt` (multisample.fbo_4_samples, fbo_8_samples, fbo_max_samples, rasterization.fbo.rbo_multisample_4, rbo_multisample_max), built from origin/main 194c17389 with `DEQP_MODULE=gles3 MSAA_FBO=1` (msaa-fbo on, `CONFIG_YAKOGL_MSAA_FBO=y`), after the A2C, S8 and TMU helper-lane fixes. Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2), not on the Raspberry Pi 4.

Image sha256: `947a403a2fe87af74c1c967ec955d3f5be6230ad4478767224d2bc5a3d6afb8d`

```
board.sh reterminal MS2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=340s measured_on=reTerminal(CM4)
v3d_deqp: build 194c17389 DONE, none failed: 72 cases, P 56 F 0 R 0 N 16 other 0
```

`RUN_BOUND=1800 tools/board.sh reterminal run <zephyr.bin> <rundir> MS2`, back to Linux through the PM watchdog.
